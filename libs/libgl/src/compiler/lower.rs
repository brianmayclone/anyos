//! AST → IR lowering pass.
//!
//! Walks the AST and emits IR instructions, allocating registers for variables,
//! temporaries, and built-in outputs. Handles type constructors, swizzles,
//! built-in function calls, and matrix operations.

use alloc::string::String;
use alloc::vec::Vec;
use super::ast::*;
use super::ir::*;
use crate::types::*;

/// Lowering context tracking register allocation and variable mappings.
struct LowerCtx {
    insts: Vec<Inst>,
    next_reg: u32,
    scratch: Vec<Reg>,
    scratch_used: usize,
    predicate: Option<Reg>,
    literals: Vec<(u32, Reg)>,
    arrays: Vec<Reg>,
    guards: Vec<Guard>,
    /// Variable name → register mapping.
    vars: Vec<(String, u32, u32)>, // (name, reg, components)
    /// Shader type.
    shader_type: GLenum,
    /// Collected declarations.
    attributes: Vec<VarInfo>,
    varyings: Vec<VarInfo>,
    uniforms: Vec<VarInfo>,
}

impl LowerCtx {
    /// Both backends evaluate straight-line expressions. Preserve the old
    /// value on the unselected path, including writes inside nested blocks.
    fn assign(&mut self, dst: Reg, src: Reg) {
        self.insts.push(match self.predicate {
            Some(mask) => Inst::Select(dst, mask, src, dst),
            None => Inst::Mov(dst, src),
        });
    }

    fn output(&mut self, name: &str, src: Reg) -> Reg {
        let reg = match self.find_var(name) {
            Some((reg, _)) => reg,
            None => {
                let reg = self.alloc_reg();
                self.vars.push((String::from(name), reg, 4));
                reg
            }
        };
        self.assign(reg, src);
        reg
    }

    // A literal has no lvalue. Only share immutable broadcasts, never a
    // constructor temporary that can be changed by a WriteMask instruction.
    fn literal(&mut self, value: f32) -> Reg {
        let bits = value.to_bits();
        if let Some((_, reg)) = self.literals.iter().find(|(k, _)| *k == bits) {
            return *reg;
        }
        let reg = self.alloc_reg();
        self.literals.push((bits, reg));
        reg
    }

    fn guarded_block(&mut self, condition: Reg, statements: &[Stmt]) -> Result<(), String> {
        let outer = self.predicate.replace(condition);
        let scope = self.vars.len();
        let index = self.guards.len();
        self.guards.push(Guard { condition, start: self.insts.len(), end: 0 });
        for statement in statements {
            lower_stmt(self, statement)?;
        }
        self.guards[index].end = self.insts.len();
        self.vars.truncate(scope);
        self.predicate = outer;
        Ok(())
    }

    fn alloc_reg(&mut self) -> u32 {
        let r = self.next_reg;
        self.next_reg += 1;
        r
    }

    // A computed expression is consumed inside its statement. Reuse its
    // slot at the next statement, never for a variable, literal, constructor
    // or matrix column. In particular TGSI treats LoadConst as an immediate
    // for the whole shader, so it cannot share storage with a scratch value.
    fn temp(&mut self) -> Reg {
        let index = self.scratch_used;
        if index == self.scratch.len() {
            let reg = self.alloc_reg();
            self.scratch.push(reg);
        }
        self.scratch_used += 1;
        self.scratch[index]
    }

    fn alloc_regs(&mut self, n: u32) -> u32 {
        let r = self.next_reg;
        self.next_reg += n;
        r
    }

    fn find_var(&self, name: &str) -> Option<(u32, u32)> {
        for (n, reg, comp) in self.vars.iter().rev() {
            if n == name { return Some((*reg, *comp)); }
        }
        None
    }
}

/// Lower an AST translation unit to IR.
pub fn lower(ast: &TranslationUnit, shader_type: GLenum) -> Result<Program, String> {
    let mut ctx = LowerCtx {
        insts: Vec::new(),
        next_reg: 0,
        scratch: Vec::new(),
        scratch_used: 0,
        predicate: None,
        literals: Vec::new(),
        arrays: Vec::new(),
        guards: Vec::new(),
        vars: Vec::new(),
        shader_type,
        attributes: Vec::new(),
        varyings: Vec::new(),
        uniforms: Vec::new(),
    };

    // First pass: collect global declarations and allocate registers
    for decl in &ast.declarations {
        match decl {
            Declaration::Precision(_, _) => {} // ignored
            Declaration::Variable(var) => {
                let reg = if var.type_spec == TypeSpec::Mat4 {
                    ctx.alloc_regs(4) // 4 registers for mat4 columns
                } else if var.type_spec == TypeSpec::Mat3 {
                    ctx.alloc_regs(3)
                } else {
                    ctx.alloc_reg()
                };
                let comp = var.type_spec.components();

                let info = VarInfo {
                    name: var.name.clone(),
                    components: comp,
                    reg,
                };

                match var.qualifier {
                    StorageQualifier::Attribute => {
                        ctx.attributes.push(info);
                    }
                    StorageQualifier::Varying => {
                        ctx.varyings.push(info);
                    }
                    StorageQualifier::Uniform => {
                        ctx.uniforms.push(info);
                    }
                    _ => {}
                }

                ctx.vars.push((var.name.clone(), reg, comp));
            }
            Declaration::Function(_) => {} // handled in second pass
        }
    }

    // Emit load instructions for inputs
    for (i, attr) in ctx.attributes.iter().enumerate() {
        ctx.insts.push(Inst::LoadAttribute(attr.reg, i as u32));
        // Broadcast scalar attributes so that float * vec3 works correctly
        if attr.components == 1 {
            ctx.insts.push(Inst::Swizzle(attr.reg, attr.reg, [0, 0, 0, 0], 4));
        }
    }
    // The JIT, software interpreter and TGSI use one vec4 slot per column.
    let mut uni_offset = 0u32;
    for uni in ctx.uniforms.iter() {
        for col in 0..uniform_slots(uni.components) {
            ctx.insts.push(Inst::LoadUniform(uni.reg + col, uni_offset));
            uni_offset += 1;
        }
    }
    if shader_type == GL_FRAGMENT_SHADER {
        for (i, vary) in ctx.varyings.iter().enumerate() {
            ctx.insts.push(Inst::LoadVarying(vary.reg, i as u32));
            // Broadcast scalar varyings (float) so that vec3 * float works correctly.
            // Without this, float varyings are [val, 0, 0, 0] and component-wise
            // multiply kills all but the first component.
            if vary.components == 1 {
                ctx.insts.push(Inst::Swizzle(vary.reg, vary.reg, [0, 0, 0, 0], 4));
            }
        }
    }

    // Second pass: lower function bodies (primarily 'main')
    for decl in &ast.declarations {
        if let Declaration::Function(func) = decl {
            let first = ctx.insts.len();
            lower_function_body(&mut ctx, func)?;
            // Until calls are lowered, an inlined helper could kill pixels
            // even when it was never invoked.
            if func.name != "main" && ctx.insts[first..].iter().any(Inst::is_discard) {
                return Err(String::from("discard outside main is unsupported"));
            }
        }
    }

    if ctx.next_reg as usize > MAX_REGS {
        return Err(String::from("shader exceeds register storage"));
    }
    // A literal first encountered inside a skipped arm can still be read
    // afterwards. Materialize the immutable pool in the shared prologue.
    for guard in &mut ctx.guards {
        guard.start += ctx.literals.len();
        guard.end += ctx.literals.len();
    }
    ctx.insts.splice(0..0, ctx.literals.into_iter().map(|(bits, reg)| {
        Inst::LoadConst(reg, [f32::from_bits(bits); 4])
    }));
    Ok(Program {
        instructions: ctx.insts,
        guards: ctx.guards,
        num_regs: ctx.next_reg,
        attributes: ctx.attributes,
        varyings: ctx.varyings,
        uniforms: ctx.uniforms,
        arrays: ctx.arrays,
        locals: Vec::new(),
    })
}

fn lower_function_body(ctx: &mut LowerCtx, func: &FunctionDef) -> Result<(), String> {
    if func.name == "main" {
        for name in if ctx.shader_type == GL_VERTEX_SHADER {
            &["gl_Position", "gl_PointSize"][..]
        } else {
            &["gl_FragColor"][..]
        } {
            let reg = ctx.alloc_reg();
            ctx.vars.push((String::from(*name), reg, 4));
        }
    }
    for stmt in &func.body {
        lower_stmt(ctx, stmt)?;
    }
    Ok(())
}

fn lower_stmt(ctx: &mut LowerCtx, stmt: &Stmt) -> Result<(), String> {
    // A nested statement inherits all active condition masks until both
    // arms have completed. Even an assignment to the source of a condition
    // must not change its captured value.
    let mark = ctx.scratch_used;
    match stmt {
        Stmt::VarDecl(var) => {
            let reg = if var.type_spec == TypeSpec::Mat4 {
                ctx.alloc_regs(4)
            } else if var.type_spec == TypeSpec::Mat3 {
                ctx.alloc_regs(3)
            } else {
                ctx.alloc_reg()
            };
            let comp = var.type_spec.components();
            ctx.vars.push((var.name.clone(), reg, comp));
            if let Some(init) = &var.initializer {
                let src = lower_expr(ctx, init)?;
                if comp == 16 || comp == 9 {
                    for c in 0..uniform_slots(comp) {
                        ctx.insts.push(Inst::Mov(reg + c, src + c));
                    }
                } else {
                    ctx.insts.push(Inst::Mov(reg, src));
                }
            }
        }
        Stmt::Assign(lhs, rhs) => {
            let src = lower_expr(ctx, rhs)?;
            lower_assign(ctx, lhs, src)?;
        }
        Stmt::CompoundAssign(lhs, op, rhs) => {
            let lhs_val = lower_expr(ctx, lhs)?;
            let rhs_val = lower_expr(ctx, rhs)?;
            let result = ctx.temp();
            let inst = match op {
                CompoundOp::Add => Inst::Add(result, lhs_val, rhs_val),
                CompoundOp::Sub => Inst::Sub(result, lhs_val, rhs_val),
                CompoundOp::Mul => Inst::Mul(result, lhs_val, rhs_val),
                CompoundOp::Div => Inst::Div(result, lhs_val, rhs_val),
            };
            ctx.insts.push(inst);
            lower_assign(ctx, lhs, result)?;
        }
        Stmt::Return(_) if ctx.predicate.is_some() => {
            return Err(String::from("conditional return is unsupported"));
        }
        Stmt::Return(Some(expr)) => {
            let val = lower_expr(ctx, expr)?;
            // In main(), return is implicit — but store output anyway
            if ctx.shader_type == GL_VERTEX_SHADER {
                ctx.insts.push(Inst::StorePosition(val));
            } else {
                ctx.insts.push(Inst::StoreFragColor(val));
            }
        }
        Stmt::Return(None) => {}
        Stmt::Expr(expr) => {
            lower_expr(ctx, expr)?;
        }
        Stmt::If(cond, then_body, else_body) => {
            let source = lower_expr(ctx, cond)?;
            // The body may modify the condition's source variable. Capture
            // it before executing either arm and broadcast scalar booleans.
            let combined = ctx.temp();
            ctx.insts.push(Inst::Swizzle(combined, source, [0; 4], 4));
            let outer = ctx.predicate;
            if let Some(parent) = outer {
                ctx.insts.push(Inst::Mul(combined, combined, parent));
            }
            ctx.guarded_block(combined, then_body)?;
            if let Some(else_stmts) = else_body {
                let inverse = ctx.temp();
                if let Some(parent) = outer {
                    ctx.insts.push(Inst::Sub(inverse, parent, combined));
                } else {
                    let one = ctx.literal(1.0);
                    ctx.insts.push(Inst::Sub(inverse, one, combined));
                }
                ctx.guarded_block(inverse, else_stmts)?;
            }
        }
        Stmt::For(init, cond, inc, body) => {
            // Unrolled loop support would go here; for Phase 1 just execute body once
            let first = ctx.insts.len();
            lower_stmt(ctx, init)?;
            let _ = lower_expr(ctx, cond)?;
            for s in body {
                lower_stmt(ctx, s)?;
            }
            lower_stmt(ctx, inc)?;
            if ctx.insts[first..].iter().any(Inst::is_discard) {
                return Err(String::from("discard inside a loop is unsupported"));
            }
        }
        Stmt::Discard if ctx.shader_type != GL_FRAGMENT_SHADER => {
            return Err(String::from("discard requires a fragment shader"));
        }
        Stmt::Discard => {
            ctx.insts.push(ctx.predicate.map_or(Inst::Discard, Inst::DiscardIf));
        }
    }
    ctx.scratch_used = mark;
    Ok(())
}

fn lower_assign(ctx: &mut LowerCtx, lhs: &Expr, src: u32) -> Result<(), String> {
    match lhs {
        Expr::Ident(name) => {
            if name == "gl_Position" {
                let reg = ctx.output(name, src);
                ctx.insts.push(Inst::StorePosition(reg));
            } else if name == "gl_FragColor" {
                let reg = ctx.output(name, src);
                ctx.insts.push(Inst::StoreFragColor(reg));
            } else if name == "gl_PointSize" {
                let reg = ctx.output(name, src);
                ctx.insts.push(Inst::StorePointSize(reg));
            } else if let Some((reg, comp)) = ctx.find_var(name) {
                // Check if this is a varying being written in vertex shader
                if ctx.shader_type == GL_VERTEX_SHADER {
                    for (i, v) in ctx.varyings.iter().enumerate() {
                        if v.name == *name {
                            ctx.assign(reg, src);
                            ctx.insts.push(Inst::StoreVarying(i as u32, reg));
                            return Ok(());
                        }
                    }
                }
                if comp == 16 || comp == 9 {
                    for c in 0..uniform_slots(comp) {
                        ctx.assign(reg + c, src + c);
                    }
                } else {
                    ctx.assign(reg, src);
                }
            }
        }
        Expr::Swizzle(base_expr, swiz) => {
            if let Expr::Ident(name) = base_expr.as_ref() {
                if let Some((reg, _)) = ctx.find_var(&name) {
                    // Write-masked swizzle assignment
                    let mask = swizzle_write_mask(swiz);
                    let src = match lane_order(swiz) {
                        Some(order) => {
                            let placed = ctx.alloc_reg();
                            ctx.insts.push(Inst::Swizzle(placed, src, order, 4));
                            placed
                        }
                        None => src,
                    };
                    let tmp = ctx.alloc_reg();
                    ctx.insts.push(Inst::Mov(tmp, reg));
                    ctx.insts.push(Inst::WriteMask(tmp, src, mask));
                    ctx.assign(reg, tmp);
                    return Ok(());
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// Estimate the component count of an expression without lowering it.
/// Used to detect mat4*vec4 → MatMul4 in binary multiply.
fn expr_component_hint(ctx: &LowerCtx, expr: &Expr) -> u32 {
    match expr {
        Expr::Ident(name) => {
            if let Some((_, comp)) = ctx.find_var(name) {
                comp
            } else {
                4
            }
        }
        Expr::Call(name, _) => match name.as_str() {
            "float" => 1,
            "vec2" => 2,
            "vec3" => 3,
            "vec4" => 4,
            "mat3" => 9,
            "mat4" => 16,
            _ => 4,
        },
        Expr::FloatLit(_) | Expr::IntLit(_) | Expr::BoolLit(_) => 1,
        Expr::Binary(lhs, BinOp::Mul, rhs) => {
            let left = expr_component_hint(ctx, lhs);
            let right = expr_component_hint(ctx, rhs);
            match (left, right) {
                (16, 4) | (9, 3) => right,
                _ => left,
            }
        }
        Expr::Binary(lhs, _, _) => expr_component_hint(ctx, lhs),
        _ => 4,
    }
}

/// Number of components of a value, `None` where it is not certain.
fn exact_size(ctx: &LowerCtx, expr: &Expr) -> Option<u32> {
    let widest = |args: &[Expr]| -> Option<u32> {
        let mut size = 1;
        for arg in args {
            size = size.max(exact_size(ctx, arg)?);
        }
        Some(size)
    };
    match expr {
        Expr::FloatLit(_) | Expr::IntLit(_) | Expr::BoolLit(_) => Some(1),
        Expr::Ident(name) => ctx.find_var(name).map(|v| v.1),
        Expr::Swizzle(_, lanes) => Some(lanes.len() as u32),
        Expr::Unary(_, of) => exact_size(ctx, of),
        Expr::Binary(a, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, b) => {
            match (exact_size(ctx, a)?, exact_size(ctx, b)?) {
                (1, n) | (n, 1) => Some(n),
                (16, 4) | (4, 16) => Some(4),
                (9, 3) | (3, 9) => Some(3),
                (a, b) => (a == b).then_some(a),
            }
        }
        Expr::Ternary(_, a, b) => exact_size(ctx, a).filter(|a| exact_size(ctx, b) == Some(*a)),
        Expr::Call(name, args) => match name.as_str() {
            "float" | "dot" | "length" | "distance" => Some(1),
            "vec2" => Some(2),
            "vec3" | "cross" => Some(3),
            "vec4" | "texture2D" | "texture2DArray" => Some(4),
            "abs" | "floor" | "fract" | "sqrt" | "inversesqrt" | "sin" | "cos" | "normalize" | "pow" | "min" | "max"
            | "clamp" | "mix" | "mod" | "reflect" => widest(args),
            _ => None,
        },
        _ => None,
    }
}

/// `a.x * b.x + a.y * b.y`. The other lanes of a register that holds two
/// components are undefined, so the product of three must not read them.
fn dot2(ctx: &mut LowerCtx, a: Reg, b: Reg) -> Reg {
    let product = ctx.temp();
    ctx.insts.push(Inst::Mul(product, a, b));
    let (x, y, r) = (ctx.temp(), ctx.temp(), ctx.temp());
    ctx.insts.push(Inst::Swizzle(x, product, [0; 4], 1));
    ctx.insts.push(Inst::Swizzle(y, product, [1; 4], 1));
    ctx.insts.push(Inst::Add(r, x, y));
    r
}

fn lower_expr(ctx: &mut LowerCtx, expr: &Expr) -> Result<u32, String> {
    match expr {
        Expr::FloatLit(v) => Ok(ctx.literal(*v)),
        Expr::IntLit(v) => Ok(ctx.literal(*v as f32)),
        Expr::BoolLit(v) => Ok(ctx.literal(if *v { 1.0 } else { 0.0 })),
        Expr::Ident(name) => {
            if let Some((reg, _)) = ctx.find_var(name) {
                Ok(reg)
            } else {
                // Could be gl_Position etc. — return a temp
                let r = ctx.alloc_reg();
                ctx.insts.push(Inst::LoadConst(r, [0.0; 4]));
                Ok(r)
            }
        }
        Expr::Binary(lhs, op, rhs) => {
            // Detect mat*vec for matrix multiply before lowering operands
            let left_comp = expr_component_hint(ctx, lhs);
            let right_comp = expr_component_hint(ctx, rhs);

            let a = lower_expr(ctx, lhs)?;
            let b = lower_expr(ctx, rhs)?;
            // A matrix occupies consecutive column registers. Multiplying
            // matrices transforms each column of the right-hand operand.
            if matches!(op, BinOp::Mul) && left_comp == right_comp && matches!(left_comp, 9 | 16) {
                let columns = if left_comp == 16 { 4 } else { 3 };
                let result = ctx.alloc_regs(columns);
                for i in 0..columns {
                    ctx.insts.push(if columns == 4 {
                        Inst::MatMul4(result + i, a, b + i)
                    } else {
                        Inst::MatMul3(result + i, a, b + i)
                    });
                }
                return Ok(result);
            }
            let r = ctx.temp();
            let inst = match op {
                BinOp::Add => Inst::Add(r, a, b),
                BinOp::Sub => Inst::Sub(r, a, b),
                BinOp::Mul => {
                    if left_comp == 16 && right_comp <= 4 {
                        // mat4 * vec4 → matrix-vector multiply
                        Inst::MatMul4(r, a, b)
                    } else if left_comp == 9 && right_comp <= 3 {
                        // mat3 * vec3 → matrix-vector multiply
                        Inst::MatMul3(r, a, b)
                    } else {
                        Inst::Mul(r, a, b)
                    }
                }
                BinOp::Div => Inst::Div(r, a, b),
                BinOp::Less => Inst::CmpLt(r, a, b),
                BinOp::Greater => Inst::CmpLt(r, b, a),
                BinOp::Eq => Inst::CmpEq(r, a, b),
                BinOp::NotEq => {
                    ctx.insts.push(Inst::CmpEq(r, a, b));
                    let neg = ctx.temp();
                    let one = ctx.literal(1.0);
                    ctx.insts.push(Inst::Sub(neg, one, r));
                    return Ok(neg);
                }
                BinOp::LessEq | BinOp::GreaterEq => {
                    // a <= b  ↔  !(b < a)
                    let (la, lb) = if matches!(op, BinOp::LessEq) { (b, a) } else { (a, b) };
                    ctx.insts.push(Inst::CmpLt(r, la, lb));
                    let neg = ctx.temp();
                    let one = ctx.literal(1.0);
                    ctx.insts.push(Inst::Sub(neg, one, r));
                    return Ok(neg);
                }
                BinOp::And => Inst::Mul(r, a, b), // logical and via multiply
                BinOp::Or => {
                    // a || b = clamp(a + b, 0, 1)
                    ctx.insts.push(Inst::Add(r, a, b));
                    let zero = ctx.alloc_reg();
                    let one = ctx.alloc_reg();
                    ctx.insts.push(Inst::LoadConst(zero, [0.0; 4]));
                    ctx.insts.push(Inst::LoadConst(one, [1.0; 4]));
                    let clamped = ctx.temp();
                    ctx.insts.push(Inst::Clamp(clamped, r, zero, one));
                    return Ok(clamped);
                }
            };
            ctx.insts.push(inst);
            Ok(r)
        }
        Expr::Unary(UnaryOp::Neg, sub) => {
            let a = lower_expr(ctx, sub)?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Neg(r, a));
            Ok(r)
        }
        Expr::Unary(UnaryOp::Not, sub) => {
            let a = lower_expr(ctx, sub)?;
            let r = ctx.temp();
            let one = ctx.alloc_reg();
            ctx.insts.push(Inst::LoadConst(one, [1.0; 4]));
            ctx.insts.push(Inst::Sub(r, one, a));
            Ok(r)
        }
        Expr::Ternary(cond, then_expr, else_expr) => {
            let c = lower_expr(ctx, cond)?;
            let a = lower_expr(ctx, then_expr)?;
            let b = lower_expr(ctx, else_expr)?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Select(r, c, a, b));
            Ok(r)
        }
        Expr::Call(name, args) => lower_call(ctx, name, args),
        Expr::Swizzle(base, swiz) => {
            let src = lower_expr(ctx, base)?;
            let r = ctx.temp();
            let (indices, count) = parse_swizzle(swiz);
            ctx.insts.push(Inst::Swizzle(r, src, indices, count));
            Ok(r)
        }
        Expr::Field(base, field) => {
            // Treat as swizzle if single component
            let src = lower_expr(ctx, base)?;
            let r = ctx.temp();
            let (indices, count) = parse_swizzle(field);
            ctx.insts.push(Inst::Swizzle(r, src, indices, count));
            Ok(r)
        }
        Expr::Index(base, index) => {
            // For mat4[i] → access column register
            let base_reg = lower_expr(ctx, base)?;
            let _ = lower_expr(ctx, index)?;
            // Simplified: just return base for now (full indexing in Phase 3)
            Ok(base_reg)
        }
    }
}

fn lower_call(ctx: &mut LowerCtx, name: &str, args: &[Expr]) -> Result<u32, String> {
    match name {
        // ── Type constructors ───────────────────────────────────────────
        "float" => {
            let a = if args.is_empty() {
                let r = ctx.alloc_reg();
                ctx.insts.push(Inst::LoadConst(r, [0.0; 4]));
                r
            } else {
                lower_expr(ctx, &args[0])?
            };
            Ok(a)
        }
        "vec2" => {
            let r = ctx.alloc_reg();
            match args.len() {
                1 => {
                    let a = lower_expr(ctx, &args[0])?;
                    let hint = expr_component_hint(ctx, &args[0]);
                    let indices = if hint > 1 { [0, 1, 0, 0] } else { [0, 0, 0, 0] };
                    ctx.insts.push(Inst::Swizzle(r, a, indices, 2));
                }
                2 => {
                    let a = lower_expr(ctx, &args[0])?;
                    let b = lower_expr(ctx, &args[1])?;
                    // Combine x from a, y from b
                    ctx.insts.push(Inst::LoadConst(r, [0.0; 4]));
                    ctx.insts.push(Inst::WriteMask(r, a, 0x1));
                    let tmp = ctx.alloc_reg();
                    ctx.insts.push(Inst::Swizzle(tmp, b, [0, 0, 0, 0], 4));
                    ctx.insts.push(Inst::WriteMask(r, tmp, 0x2));
                }
                _ => { ctx.insts.push(Inst::LoadConst(r, [0.0; 4])); }
            }
            Ok(r)
        }
        "vec3" => {
            let r = ctx.alloc_reg();
            match args.len() {
                1 => {
                    let a = lower_expr(ctx, &args[0])?;
                    let hint = expr_component_hint(ctx, &args[0]);
                    let indices = if hint > 1 { [0, 1, 2, 0] } else { [0, 0, 0, 0] };
                    ctx.insts.push(Inst::Swizzle(r, a, indices, 3));
                }
                3 => {
                    let x = lower_expr(ctx, &args[0])?;
                    let y = lower_expr(ctx, &args[1])?;
                    let z = lower_expr(ctx, &args[2])?;
                    ctx.insts.push(Inst::LoadConst(r, [0.0; 4]));
                    ctx.insts.push(Inst::WriteMask(r, x, 0x1));
                    let tmp_y = ctx.alloc_reg();
                    ctx.insts.push(Inst::Swizzle(tmp_y, y, [0, 0, 0, 0], 4));
                    ctx.insts.push(Inst::WriteMask(r, tmp_y, 0x2));
                    let tmp_z = ctx.alloc_reg();
                    ctx.insts.push(Inst::Swizzle(tmp_z, z, [0, 0, 0, 0], 4));
                    ctx.insts.push(Inst::WriteMask(r, tmp_z, 0x4));
                }
                _ => {
                    // vec3(vec2, float) or other combos — simplified
                    let a = lower_expr(ctx, &args[0])?;
                    ctx.insts.push(Inst::Mov(r, a));
                    if args.len() > 1 {
                        let b = lower_expr(ctx, &args[1])?;
                        let tmp = ctx.alloc_reg();
                        ctx.insts.push(Inst::Swizzle(tmp, b, [0, 0, 0, 0], 4));
                        ctx.insts.push(Inst::WriteMask(r, tmp, 0x4));
                    }
                }
            }
            Ok(r)
        }
        "vec4" => {
            let r = ctx.alloc_reg();
            match args.len() {
                1 => {
                    let a = lower_expr(ctx, &args[0])?;
                    let hint = expr_component_hint(ctx, &args[0]);
                    let indices = if hint > 1 { [0, 1, 2, 3] } else { [0, 0, 0, 0] };
                    ctx.insts.push(Inst::Swizzle(r, a, indices, 4));
                }
                4 => {
                    let x = lower_expr(ctx, &args[0])?;
                    let y = lower_expr(ctx, &args[1])?;
                    let z = lower_expr(ctx, &args[2])?;
                    let w = lower_expr(ctx, &args[3])?;
                    ctx.insts.push(Inst::LoadConst(r, [0.0; 4]));
                    ctx.insts.push(Inst::WriteMask(r, x, 0x1));
                    let ty = ctx.alloc_reg();
                    ctx.insts.push(Inst::Swizzle(ty, y, [0, 0, 0, 0], 4));
                    ctx.insts.push(Inst::WriteMask(r, ty, 0x2));
                    let tz = ctx.alloc_reg();
                    ctx.insts.push(Inst::Swizzle(tz, z, [0, 0, 0, 0], 4));
                    ctx.insts.push(Inst::WriteMask(r, tz, 0x4));
                    let tw = ctx.alloc_reg();
                    ctx.insts.push(Inst::Swizzle(tw, w, [0, 0, 0, 0], 4));
                    ctx.insts.push(Inst::WriteMask(r, tw, 0x8));
                }
                2 => {
                    // vec4(vec3, float) or vec4(vec2, vec2)
                    let a = lower_expr(ctx, &args[0])?;
                    let b = lower_expr(ctx, &args[1])?;
                    ctx.insts.push(Inst::Mov(r, a));
                    let tw = ctx.alloc_reg();
                    ctx.insts.push(Inst::Swizzle(tw, b, [0, 0, 0, 0], 4));
                    ctx.insts.push(Inst::WriteMask(r, tw, 0x8));
                }
                3 => {
                    // vec4(vec2, float, float)
                    let a = lower_expr(ctx, &args[0])?;
                    let b = lower_expr(ctx, &args[1])?;
                    let c = lower_expr(ctx, &args[2])?;
                    ctx.insts.push(Inst::Mov(r, a));
                    let tz = ctx.alloc_reg();
                    ctx.insts.push(Inst::Swizzle(tz, b, [0, 0, 0, 0], 4));
                    ctx.insts.push(Inst::WriteMask(r, tz, 0x4));
                    let tw = ctx.alloc_reg();
                    ctx.insts.push(Inst::Swizzle(tw, c, [0, 0, 0, 0], 4));
                    ctx.insts.push(Inst::WriteMask(r, tw, 0x8));
                }
                _ => { ctx.insts.push(Inst::LoadConst(r, [0.0; 4])); }
            }
            Ok(r)
        }
        "mat4" => {
            let r = ctx.alloc_regs(4);
            if args.len() == 1 {
                // mat4(float) — diagonal matrix
                let diag = lower_expr(ctx, &args[0])?;
                let zero = ctx.alloc_reg();
                ctx.insts.push(Inst::LoadConst(zero, [0.0; 4]));
                for col in 0..4u32 {
                    ctx.insts.push(Inst::Mov(r + col, zero));
                    // Set diagonal element
                    let mask = 1u8 << col;
                    ctx.insts.push(Inst::WriteMask(r + col, diag, mask));
                }
            } else if args.len() == 16 {
                // mat4(16 floats) — column-major
                for col in 0..4u32 {
                    let c0 = lower_expr(ctx, &args[(col * 4) as usize])?;
                    let c1 = lower_expr(ctx, &args[(col * 4 + 1) as usize])?;
                    let c2 = lower_expr(ctx, &args[(col * 4 + 2) as usize])?;
                    let c3 = lower_expr(ctx, &args[(col * 4 + 3) as usize])?;
                    ctx.insts.push(Inst::LoadConst(r + col, [0.0; 4]));
                    ctx.insts.push(Inst::WriteMask(r + col, c0, 0x1));
                    let t1 = ctx.alloc_reg();
                    ctx.insts.push(Inst::Swizzle(t1, c1, [0, 0, 0, 0], 1));
                    ctx.insts.push(Inst::WriteMask(r + col, t1, 0x2));
                    let t2 = ctx.alloc_reg();
                    ctx.insts.push(Inst::Swizzle(t2, c2, [0, 0, 0, 0], 1));
                    ctx.insts.push(Inst::WriteMask(r + col, t2, 0x4));
                    let t3 = ctx.alloc_reg();
                    ctx.insts.push(Inst::Swizzle(t3, c3, [0, 0, 0, 0], 1));
                    ctx.insts.push(Inst::WriteMask(r + col, t3, 0x8));
                }
            }
            Ok(r)
        }
        "mat3" => {
            let r = ctx.alloc_regs(3);
            if args.len() == 1 {
                let diag = lower_expr(ctx, &args[0])?;
                let zero = ctx.alloc_reg();
                ctx.insts.push(Inst::LoadConst(zero, [0.0; 4]));
                for col in 0..3u32 {
                    ctx.insts.push(Inst::Mov(r + col, zero));
                    let mask = 1u8 << col;
                    ctx.insts.push(Inst::WriteMask(r + col, diag, mask));
                }
            }
            Ok(r)
        }

        // ── Built-in functions ──────────────────────────────────────────
        "texture2D" | "texture2DArray" => {
            if args.len() < 2 { return Err(alloc::format!("{} requires 2 args", name)); }
            let sampler = lower_expr(ctx, &args[0])?;
            let coord = lower_expr(ctx, &args[1])?;
            let r = ctx.temp();
            if name == "texture2DArray" && !ctx.arrays.contains(&sampler) { ctx.arrays.push(sampler); }
            ctx.insts.push(Inst::TexSample(r, sampler, coord));
            Ok(r)
        }
        "normalize" => {
            if args.is_empty() { return Err(String::from("normalize requires 1 arg")); }
            let two = exact_size(ctx, &args[0]) == Some(2);
            let a = lower_expr(ctx, &args[0])?;
            if two {
                let square = dot2(ctx, a, a);
                let (k, r) = (ctx.temp(), ctx.temp());
                ctx.insts.push(Inst::Rsqrt(k, square));
                ctx.insts.push(Inst::Mul(r, a, k));
                return Ok(r);
            }
            let r = ctx.temp();
            ctx.insts.push(Inst::Normalize(r, a));
            Ok(r)
        }
        "dot" => {
            if args.len() < 2 { return Err(String::from("dot requires 2 args")); }
            let size = exact_size(ctx, &args[0]).or_else(|| exact_size(ctx, &args[1]));
            let a = lower_expr(ctx, &args[0])?;
            let b = lower_expr(ctx, &args[1])?;
            if size == Some(2) {
                return Ok(dot2(ctx, a, b));
            }
            let r = ctx.temp();
            ctx.insts.push(if size == Some(4) { Inst::Dp4(r, a, b) } else { Inst::Dp3(r, a, b) });
            Ok(r)
        }
        "cross" => {
            if args.len() < 2 { return Err(String::from("cross requires 2 args")); }
            let a = lower_expr(ctx, &args[0])?;
            let b = lower_expr(ctx, &args[1])?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Cross(r, a, b));
            Ok(r)
        }
        "length" => {
            if args.is_empty() { return Err(String::from("length requires 1 arg")); }
            let two = exact_size(ctx, &args[0]) == Some(2);
            let a = lower_expr(ctx, &args[0])?;
            if two {
                let square = dot2(ctx, a, a);
                let r = ctx.temp();
                ctx.insts.push(Inst::Sqrt(r, square));
                return Ok(r);
            }
            let r = ctx.temp();
            ctx.insts.push(Inst::Length(r, a));
            Ok(r)
        }
        "clamp" => {
            if args.len() < 3 { return Err(String::from("clamp requires 3 args")); }
            let x = lower_expr(ctx, &args[0])?;
            let lo = lower_expr(ctx, &args[1])?;
            let hi = lower_expr(ctx, &args[2])?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Clamp(r, x, lo, hi));
            Ok(r)
        }
        "mix" => {
            if args.len() < 3 { return Err(String::from("mix requires 3 args")); }
            let a = lower_expr(ctx, &args[0])?;
            let b = lower_expr(ctx, &args[1])?;
            let t = lower_expr(ctx, &args[2])?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Mix(r, a, b, t));
            Ok(r)
        }
        "min" => {
            if args.len() < 2 { return Err(String::from("min requires 2 args")); }
            let a = lower_expr(ctx, &args[0])?;
            let b = lower_expr(ctx, &args[1])?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Min(r, a, b));
            Ok(r)
        }
        "max" => {
            if args.len() < 2 { return Err(String::from("max requires 2 args")); }
            let a = lower_expr(ctx, &args[0])?;
            let b = lower_expr(ctx, &args[1])?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Max(r, a, b));
            Ok(r)
        }
        "abs" => {
            if args.is_empty() { return Err(String::from("abs requires 1 arg")); }
            let a = lower_expr(ctx, &args[0])?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Abs(r, a));
            Ok(r)
        }
        "pow" => {
            if args.len() < 2 { return Err(String::from("pow requires 2 args")); }
            let a = lower_expr(ctx, &args[0])?;
            let b = lower_expr(ctx, &args[1])?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Pow(r, a, b));
            Ok(r)
        }
        "sqrt" => {
            if args.is_empty() { return Err(String::from("sqrt requires 1 arg")); }
            let a = lower_expr(ctx, &args[0])?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Sqrt(r, a));
            Ok(r)
        }
        "inversesqrt" => {
            if args.is_empty() { return Err(String::from("inversesqrt requires 1 arg")); }
            let a = lower_expr(ctx, &args[0])?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Rsqrt(r, a));
            Ok(r)
        }
        "sin" => {
            if args.is_empty() { return Err(String::from("sin requires 1 arg")); }
            let a = lower_expr(ctx, &args[0])?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Sin(r, a));
            Ok(r)
        }
        "cos" => {
            if args.is_empty() { return Err(String::from("cos requires 1 arg")); }
            let a = lower_expr(ctx, &args[0])?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Cos(r, a));
            Ok(r)
        }
        "reflect" => {
            if args.len() < 2 { return Err(String::from("reflect requires 2 args")); }
            let i = lower_expr(ctx, &args[0])?;
            let n = lower_expr(ctx, &args[1])?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Reflect(r, i, n));
            Ok(r)
        }
        "floor" => {
            if args.is_empty() { return Err(String::from("floor requires 1 arg")); }
            let a = lower_expr(ctx, &args[0])?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Floor(r, a));
            Ok(r)
        }
        "fract" => {
            if args.is_empty() { return Err(String::from("fract requires 1 arg")); }
            let a = lower_expr(ctx, &args[0])?;
            let r = ctx.temp();
            ctx.insts.push(Inst::Fract(r, a));
            Ok(r)
        }
        _ => {
            // Unknown function — return zero
            let r = ctx.alloc_reg();
            ctx.insts.push(Inst::LoadConst(r, [0.0; 4]));
            Ok(r)
        }
    }
}

/// Parse a swizzle string into component indices.
fn parse_swizzle(s: &str) -> ([u8; 4], u8) {
    let mut indices = [0u8; 4];
    let mut count = 0u8;
    for (i, c) in s.bytes().enumerate() {
        if i >= 4 { break; }
        indices[i] = match c {
            b'x' | b'r' | b's' => 0,
            b'y' | b'g' | b't' => 1,
            b'z' | b'b' | b'p' => 2,
            b'w' | b'a' | b'q' => 3,
            _ => 0,
        };
        count += 1;
    }
    (indices, count)
}

/// Where each lane of `v.xz = value` comes from. `None` if every part of the
/// value already stands in the lane it is written to.
fn lane_order(s: &str) -> Option<[u8; 4]> {
    let lane = |c| match c {
        b'x' | b'r' | b's' => 0,
        b'y' | b'g' | b't' => 1,
        b'z' | b'b' | b'p' => 2,
        _ => 3,
    };
    // One value is the same in all lanes.
    if s.len() < 2 || s.bytes().enumerate().all(|(i, c)| lane(c) == i) {
        return None;
    }
    let mut order = [0; 4];
    for (i, c) in s.bytes().enumerate().take(4) {
        order[lane(c)] = i as u8;
    }
    Some(order)
}

/// Compute a write mask from a swizzle string.
fn swizzle_write_mask(s: &str) -> u8 {
    let mut mask = 0u8;
    for c in s.bytes() {
        match c {
            b'x' | b'r' | b's' => mask |= 0x1,
            b'y' | b'g' | b't' => mask |= 0x2,
            b'z' | b'b' | b'p' => mask |= 0x4,
            b'w' | b'a' | b'q' => mask |= 0x8,
            _ => {}
        }
    }
    mask
}
