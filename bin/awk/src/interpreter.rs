//! Runs the rules of a program for each record of the input.

use anyos_std::{String, Vec, format, fs};

use crate::libm;
use crate::print_format::awk_sprintf;
use crate::program::{BinOp, Expr, Pattern, Rule, Stmt, UnaryOp};
use crate::regex::{regex_match, regex_sub};
use crate::value::Value;

pub(crate) struct Interpreter {
    vars: Vec<(String, Value)>,
    arrays: Vec<(String, Vec<(String, Value)>)>,
    fields: Vec<String>,
    nr: u32,
    pub(crate) fnr: u32,
    pub(crate) fs: String,
    ofs: String,
    ors: String,
    nf: u32,
    rng_state: u32,
}

impl Interpreter {
    pub(crate) fn new() -> Self {
        Interpreter {
            vars: Vec::new(),
            arrays: Vec::new(),
            fields: Vec::new(),
            nr: 0,
            fnr: 0,
            fs: String::from(" "),
            ofs: String::from(" "),
            ors: String::from("\n"),
            nf: 0,
            rng_state: 12345,
        }
    }

    fn get_var(&self, name: &str) -> Value {
        match name {
            "NR" => Value::Num(self.nr as f64),
            "FNR" => Value::Num(self.fnr as f64),
            "NF" => Value::Num(self.nf as f64),
            "FS" => Value::Str(self.fs.clone()),
            "OFS" => Value::Str(self.ofs.clone()),
            "ORS" => Value::Str(self.ors.clone()),
            "FILENAME" => self
                .vars
                .iter()
                .find(|(n, _)| n == "FILENAME")
                .map(|(_, v)| v.clone())
                .unwrap_or(Value::Uninit),
            _ => self
                .vars
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.clone())
                .unwrap_or(Value::Uninit),
        }
    }

    pub(crate) fn set_var(&mut self, name: &str, val: Value) {
        match name {
            "NR" => self.nr = val.as_num() as u32,
            "FNR" => self.fnr = val.as_num() as u32,
            "NF" => self.nf = val.as_num() as u32,
            "FS" => self.fs = val.as_str(),
            "OFS" => self.ofs = val.as_str(),
            "ORS" => self.ors = val.as_str(),
            _ => {
                if let Some(existing) = self.vars.iter_mut().find(|(n, _)| n == name) {
                    existing.1 = val;
                } else {
                    self.vars.push((String::from(name), val));
                }
            }
        }
    }

    fn get_array(&self, name: &str, key: &str) -> Value {
        if let Some((_, entries)) = self.arrays.iter().find(|(n, _)| n == name) {
            entries
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
                .unwrap_or(Value::Uninit)
        } else {
            Value::Uninit
        }
    }

    fn set_array(&mut self, name: &str, key: &str, val: Value) {
        if let Some((_, entries)) = self.arrays.iter_mut().find(|(n, _)| n == name) {
            if let Some(entry) = entries.iter_mut().find(|(k, _)| k == key) {
                entry.1 = val;
            } else {
                entries.push((String::from(key), val));
            }
        } else {
            self.arrays
                .push((String::from(name), alloc::vec![(String::from(key), val)]));
        }
    }

    fn delete_array(&mut self, name: &str, key: &str) {
        if key.is_empty() {
            // Delete entire array
            self.arrays.retain(|(n, _)| n != name);
        } else if let Some((_, entries)) = self.arrays.iter_mut().find(|(n, _)| n == name) {
            entries.retain(|(k, _)| k != key);
        }
    }

    fn set_record(&mut self, line: &str) {
        self.fields.clear();
        self.fields.push(String::from(line)); // $0

        if self.fs == " " {
            // Default: split on whitespace
            for part in line.split_whitespace() {
                self.fields.push(String::from(part));
            }
        } else if self.fs.len() == 1 {
            let sep = self.fs.chars().next().unwrap();
            for part in line.split(sep) {
                self.fields.push(String::from(part));
            }
        } else {
            self.fields.push(String::from(line));
        }
        self.nf = (self.fields.len() - 1) as u32;
    }

    fn get_field(&self, n: u32) -> String {
        if (n as usize) < self.fields.len() {
            self.fields[n as usize].clone()
        } else {
            String::new()
        }
    }

    fn set_field(&mut self, n: u32, val: &str) {
        let idx = n as usize;
        while self.fields.len() <= idx {
            self.fields.push(String::new());
        }
        self.fields[idx] = String::from(val);
        if n > 0 {
            self.nf = (self.fields.len() - 1) as u32;
            // Rebuild $0
            let mut line = String::new();
            for i in 1..self.fields.len() {
                if i > 1 {
                    line.push_str(&self.ofs);
                }
                line.push_str(&self.fields[i]);
            }
            self.fields[0] = line;
        }
    }

    fn eval_expr(&mut self, expr: &Expr) -> Value {
        match expr {
            Expr::Num(n) => Value::Num(*n),
            Expr::Str(s) => Value::Str(s.clone()),
            Expr::Field(e) => {
                let n = self.eval_expr(e).as_num() as u32;
                Value::Str(self.get_field(n))
            }
            Expr::Var(name) => self.get_var(name),
            Expr::ArrayRef(name, idx) => {
                let key = self.eval_expr(idx).as_str();
                self.get_array(name, &key)
            }
            Expr::BinOp(lhs, op, rhs) => {
                let l = self.eval_expr(lhs);
                let r = self.eval_expr(rhs);
                match op {
                    BinOp::Add => Value::Num(l.as_num() + r.as_num()),
                    BinOp::Sub => Value::Num(l.as_num() - r.as_num()),
                    BinOp::Mul => Value::Num(l.as_num() * r.as_num()),
                    BinOp::Div => {
                        let d = r.as_num();
                        if d == 0.0 {
                            Value::Num(0.0)
                        } else {
                            Value::Num(l.as_num() / d)
                        }
                    }
                    BinOp::Mod => {
                        let d = r.as_num();
                        if d == 0.0 {
                            Value::Num(0.0)
                        } else {
                            Value::Num(l.as_num() % d)
                        }
                    }
                    BinOp::Eq => {
                        // String comparison if both look like strings
                        let ls = l.as_str();
                        let rs = r.as_str();
                        Value::Num(if ls == rs { 1.0 } else { 0.0 })
                    }
                    BinOp::Ne => {
                        let ls = l.as_str();
                        let rs = r.as_str();
                        Value::Num(if ls != rs { 1.0 } else { 0.0 })
                    }
                    BinOp::Lt => Value::Num(if l.as_num() < r.as_num() { 1.0 } else { 0.0 }),
                    BinOp::Gt => Value::Num(if l.as_num() > r.as_num() { 1.0 } else { 0.0 }),
                    BinOp::Le => Value::Num(if l.as_num() <= r.as_num() { 1.0 } else { 0.0 }),
                    BinOp::Ge => Value::Num(if l.as_num() >= r.as_num() { 1.0 } else { 0.0 }),
                    BinOp::And => Value::Num(if l.is_true() && r.is_true() { 1.0 } else { 0.0 }),
                    BinOp::Or => Value::Num(if l.is_true() || r.is_true() { 1.0 } else { 0.0 }),
                }
            }
            Expr::UnaryOp(op, e) => {
                let v = self.eval_expr(e);
                match op {
                    UnaryOp::Neg => Value::Num(-v.as_num()),
                    UnaryOp::Not => Value::Num(if v.is_true() { 0.0 } else { 1.0 }),
                }
            }
            Expr::Assign(target, val) => {
                let v = self.eval_expr(val);
                self.assign_to(target, v.clone());
                v
            }
            Expr::CompoundAssign(target, op, val) => {
                let current = self.eval_expr(target);
                let rhs = self.eval_expr(val);
                let result = match op {
                    BinOp::Add => Value::Num(current.as_num() + rhs.as_num()),
                    BinOp::Sub => Value::Num(current.as_num() - rhs.as_num()),
                    BinOp::Mul => Value::Num(current.as_num() * rhs.as_num()),
                    BinOp::Div => {
                        let d = rhs.as_num();
                        Value::Num(if d == 0.0 { 0.0 } else { current.as_num() / d })
                    }
                    _ => Value::Num(current.as_num()),
                };
                self.assign_to(target, result.clone());
                result
            }
            Expr::Incr(e, pre) => {
                let v = self.eval_expr(e).as_num();
                let new_v = Value::Num(v + 1.0);
                self.assign_to(e, new_v);
                if *pre {
                    Value::Num(v + 1.0)
                } else {
                    Value::Num(v)
                }
            }
            Expr::Decr(e, pre) => {
                let v = self.eval_expr(e).as_num();
                let new_v = Value::Num(v - 1.0);
                self.assign_to(e, new_v);
                if *pre {
                    Value::Num(v - 1.0)
                } else {
                    Value::Num(v)
                }
            }
            Expr::Match(e, pat) => {
                let s = self.eval_expr(e).as_str();
                Value::Num(if regex_match(&s, pat) { 1.0 } else { 0.0 })
            }
            Expr::NotMatch(e, pat) => {
                let s = self.eval_expr(e).as_str();
                Value::Num(if !regex_match(&s, pat) { 1.0 } else { 0.0 })
            }
            Expr::Concat(a, b) => {
                let sa = self.eval_expr(a).as_str();
                let sb = self.eval_expr(b).as_str();
                Value::Str(format!("{}{}", sa, sb))
            }
            Expr::Call(name, args) => self.call_func(name, args),
            Expr::Getline => Value::Num(0.0),
            Expr::In(name, idx) => {
                let key = self.eval_expr(idx).as_str();
                if let Some((_, entries)) = self.arrays.iter().find(|(n, _)| n == name) {
                    Value::Num(if entries.iter().any(|(k, _)| k == &key) {
                        1.0
                    } else {
                        0.0
                    })
                } else {
                    Value::Num(0.0)
                }
            }
        }
    }

    fn assign_to(&mut self, target: &Expr, val: Value) {
        match target {
            Expr::Var(name) => self.set_var(name, val),
            Expr::Field(e) => {
                let n = self.eval_expr(e).as_num() as u32;
                self.set_field(n, &val.as_str());
            }
            Expr::ArrayRef(name, idx) => {
                let key = self.eval_expr(idx).as_str();
                self.set_array(name, &key, val);
            }
            _ => {}
        }
    }

    fn call_func(&mut self, name: &str, args: &[Expr]) -> Value {
        match name {
            "length" => {
                let s = if args.is_empty() {
                    self.get_field(0)
                } else {
                    self.eval_expr(&args[0]).as_str()
                };
                Value::Num(s.len() as f64)
            }
            "substr" => {
                let s = self.eval_expr(&args[0]).as_str();
                let start = (self.eval_expr(&args[1]).as_num() as usize).saturating_sub(1); // 1-indexed
                let len = if args.len() > 2 {
                    self.eval_expr(&args[2]).as_num() as usize
                } else {
                    s.len()
                };
                let end = (start + len).min(s.len());
                if start < s.len() {
                    Value::Str(String::from(&s[start..end]))
                } else {
                    Value::Str(String::new())
                }
            }
            "index" => {
                let s = self.eval_expr(&args[0]).as_str();
                let needle = self.eval_expr(&args[1]).as_str();
                match s.find(&*needle) {
                    Some(pos) => Value::Num((pos + 1) as f64), // 1-indexed
                    None => Value::Num(0.0),
                }
            }
            "split" => {
                let s = self.eval_expr(&args[0]).as_str();
                let arr_name = match &args[1] {
                    Expr::Var(n) => n.clone(),
                    _ => String::from("_split"),
                };
                let sep = if args.len() > 2 {
                    self.eval_expr(&args[2]).as_str()
                } else {
                    self.fs.clone()
                };
                // Clear array
                self.delete_array(&arr_name, "");
                let parts: Vec<&str> = if sep == " " {
                    s.split_whitespace().collect()
                } else if sep.len() == 1 {
                    s.split(sep.chars().next().unwrap()).collect()
                } else {
                    alloc::vec![s.as_str()]
                };
                for (i, part) in parts.iter().enumerate() {
                    let key = format!("{}", i + 1);
                    self.set_array(&arr_name, &key, Value::Str(String::from(*part)));
                }
                Value::Num(parts.len() as f64)
            }
            "sub" | "gsub" => {
                let pat = self.eval_expr(&args[0]).as_str();
                let repl = self.eval_expr(&args[1]).as_str();
                let target_str = if args.len() > 2 {
                    self.eval_expr(&args[2]).as_str()
                } else {
                    self.get_field(0)
                };
                let global = name == "gsub";
                let (result, count) = regex_sub(&target_str, &pat, &repl, global);
                if args.len() > 2 {
                    self.assign_to(&args[2], Value::Str(result));
                } else {
                    self.set_field(0, &result);
                }
                Value::Num(count as f64)
            }
            "sprintf" => {
                if args.is_empty() {
                    return Value::Str(String::new());
                }
                let fmt = self.eval_expr(&args[0]).as_str();
                let vals: Vec<Value> = args[1..].iter().map(|a| self.eval_expr(a)).collect();
                Value::Str(awk_sprintf(&fmt, &vals))
            }
            "tolower" => {
                let s = self.eval_expr(&args[0]).as_str();
                let mut result = String::new();
                for c in s.chars() {
                    if c >= 'A' && c <= 'Z' {
                        result.push((c as u8 + 32) as char);
                    } else {
                        result.push(c);
                    }
                }
                Value::Str(result)
            }
            "toupper" => {
                let s = self.eval_expr(&args[0]).as_str();
                let mut result = String::new();
                for c in s.chars() {
                    if c >= 'a' && c <= 'z' {
                        result.push((c as u8 - 32) as char);
                    } else {
                        result.push(c);
                    }
                }
                Value::Str(result)
            }
            "sin" => {
                let n = self.eval_expr(&args[0]).as_num();
                Value::Num(libm::sin(n))
            }
            "cos" => {
                let n = self.eval_expr(&args[0]).as_num();
                Value::Num(libm::cos(n))
            }
            "sqrt" => {
                let n = self.eval_expr(&args[0]).as_num();
                Value::Num(libm::sqrt(n))
            }
            "log" => {
                let n = self.eval_expr(&args[0]).as_num();
                Value::Num(libm::log(n))
            }
            "exp" => {
                let n = self.eval_expr(&args[0]).as_num();
                Value::Num(libm::exp(n))
            }
            "int" => {
                let n = self.eval_expr(&args[0]).as_num();
                Value::Num((n as i64) as f64)
            }
            "rand" => {
                // Simple LCG
                self.rng_state = self.rng_state.wrapping_mul(1103515245).wrapping_add(12345);
                let val = ((self.rng_state >> 16) & 0x7FFF) as f64 / 32768.0;
                Value::Num(val)
            }
            "srand" => {
                let old = self.rng_state;
                if !args.is_empty() {
                    self.rng_state = self.eval_expr(&args[0]).as_num() as u32;
                }
                Value::Num(old as f64)
            }
            _ => Value::Uninit,
        }
    }

    fn exec_stmt(&mut self, stmt: &Stmt) -> StmtResult {
        match stmt {
            Stmt::ExprStmt(expr) => {
                self.eval_expr(expr);
                StmtResult::Continue
            }
            Stmt::Print(exprs, output_file) => {
                let mut out = String::new();
                for (i, expr) in exprs.iter().enumerate() {
                    if i > 0 {
                        out.push_str(&self.ofs);
                    }
                    out.push_str(&self.eval_expr(expr).as_str());
                }
                out.push_str(&self.ors);
                if let Some(file) = output_file {
                    let resolved = self.get_var(file).as_str();
                    let target = if resolved.is_empty() {
                        file.as_str()
                    } else {
                        &resolved
                    };
                    let existing = fs::read_to_string(target).unwrap_or_default();
                    let combined = format!("{}{}", existing, out);
                    let _ = fs::write_bytes(target, combined.as_bytes());
                } else {
                    anyos_std::print!("{}", out);
                }
                StmtResult::Continue
            }
            Stmt::Printf(exprs, output_file) => {
                if exprs.is_empty() {
                    return StmtResult::Continue;
                }
                let fmt = self.eval_expr(&exprs[0]).as_str();
                let vals: Vec<Value> = exprs[1..].iter().map(|a| self.eval_expr(a)).collect();
                let out = awk_sprintf(&fmt, &vals);
                if let Some(file) = output_file {
                    let resolved = self.get_var(file).as_str();
                    let target = if resolved.is_empty() {
                        file.as_str()
                    } else {
                        &resolved
                    };
                    let existing = fs::read_to_string(target).unwrap_or_default();
                    let combined = format!("{}{}", existing, out);
                    let _ = fs::write_bytes(target, combined.as_bytes());
                } else {
                    anyos_std::print!("{}", out);
                }
                StmtResult::Continue
            }
            Stmt::If(cond, then_stmt, else_stmt) => {
                let v = self.eval_expr(cond);
                if v.is_true() {
                    self.exec_stmt(then_stmt)
                } else if let Some(els) = else_stmt {
                    self.exec_stmt(els)
                } else {
                    StmtResult::Continue
                }
            }
            Stmt::While(cond, body) => {
                let mut limit = 100000u32;
                while self.eval_expr(cond).is_true() && limit > 0 {
                    limit -= 1;
                    match self.exec_stmt(body) {
                        StmtResult::Next => return StmtResult::Next,
                        StmtResult::Exit(c) => return StmtResult::Exit(c),
                        _ => {}
                    }
                }
                StmtResult::Continue
            }
            Stmt::DoWhile(body, cond) => {
                let mut limit = 100000u32;
                loop {
                    if limit == 0 {
                        break;
                    }
                    limit -= 1;
                    match self.exec_stmt(body) {
                        StmtResult::Next => return StmtResult::Next,
                        StmtResult::Exit(c) => return StmtResult::Exit(c),
                        _ => {}
                    }
                    if !self.eval_expr(cond).is_true() {
                        break;
                    }
                }
                StmtResult::Continue
            }
            Stmt::For(init, cond, update, body) => {
                self.exec_stmt(init);
                let mut limit = 100000u32;
                while self.eval_expr(cond).is_true() && limit > 0 {
                    limit -= 1;
                    match self.exec_stmt(body) {
                        StmtResult::Next => return StmtResult::Next,
                        StmtResult::Exit(c) => return StmtResult::Exit(c),
                        _ => {}
                    }
                    self.exec_stmt(update);
                }
                StmtResult::Continue
            }
            Stmt::ForIn(var, arr_name, body) => {
                let keys: Vec<String> =
                    if let Some((_, entries)) = self.arrays.iter().find(|(n, _)| n == arr_name) {
                        entries.iter().map(|(k, _)| k.clone()).collect()
                    } else {
                        Vec::new()
                    };
                for key in keys {
                    self.set_var(var, Value::Str(key));
                    match self.exec_stmt(body) {
                        StmtResult::Next => return StmtResult::Next,
                        StmtResult::Exit(c) => return StmtResult::Exit(c),
                        _ => {}
                    }
                }
                StmtResult::Continue
            }
            Stmt::Block(stmts) => {
                for s in stmts {
                    match self.exec_stmt(s) {
                        StmtResult::Continue => {}
                        other => return other,
                    }
                }
                StmtResult::Continue
            }
            Stmt::Next => StmtResult::Next,
            Stmt::Exit(code) => {
                let c = code
                    .as_ref()
                    .map(|e| self.eval_expr(e).as_num() as u32)
                    .unwrap_or(0);
                StmtResult::Exit(c)
            }
            Stmt::Delete(name, idx) => {
                let key = self.eval_expr(idx).as_str();
                self.delete_array(name, &key);
                StmtResult::Continue
            }
        }
    }

    /// Run all BEGIN rules.
    pub(crate) fn run_begin(&mut self, rules: &[Rule]) {
        for rule in rules {
            if let Pattern::Begin = rule.pattern {
                for stmt in &rule.action {
                    if let StmtResult::Exit(c) = self.exec_stmt(stmt) {
                        anyos_std::process::exit(c);
                    }
                }
            }
        }
    }

    /// Process one input record against the main rules (streaming: the
    /// caller feeds lines one at a time, so input size is unbounded).
    pub(crate) fn process_line(&mut self, rules: &[Rule], line: &str) {
        self.nr += 1;
        self.fnr += 1;
        self.set_record(line);

        for rule in rules {
            let matches = match &rule.pattern {
                Pattern::Begin | Pattern::End => false,
                Pattern::All => true,
                Pattern::Regex(pat) => regex_match(line, pat),
                Pattern::Expr(expr) => self.eval_expr(expr).is_true(),
            };
            if matches {
                for stmt in &rule.action {
                    match self.exec_stmt(stmt) {
                        StmtResult::Next => return,
                        StmtResult::Exit(c) => {
                            // Run END rules before exit
                            self.run_end(rules);
                            anyos_std::process::exit(c);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    pub(crate) fn run_end(&mut self, rules: &[Rule]) {
        for rule in rules {
            if let Pattern::End = rule.pattern {
                for stmt in &rule.action {
                    match self.exec_stmt(stmt) {
                        StmtResult::Exit(c) => {
                            anyos_std::process::exit(c);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

enum StmtResult {
    Continue,
    Next,
    Exit(u32),
}
