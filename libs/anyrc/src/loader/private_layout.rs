//! Preserve the positions and sizes of private fields across crate boundaries.
//! Public names still come from the source interface. Layout records carry
//! only a public type path and the storage slots of its private fields.
use crate::ast::{Expr, FieldDef, Item, Literal, Path, PathSegment, Ty, Visibility};
use crate::codegen::layout::Layouts;
use crate::hir::{HirItem, HirItemKind};
use crate::intern::Interner;
use crate::prelude::*;

#[derive(Clone, Debug, PartialEq)]
pub struct PrivateLayout {
    pub path: String,
    pub slots: Vec<(u32, u32)>,
}

pub(crate) fn collect(
    items: &[HirItem],
    names: &Interner,
    layouts: &Layouts,
) -> Vec<PrivateLayout> {
    let mut records = Vec::new();
    visit(items, names, layouts, "", &mut records);
    records
}

fn visit(
    items: &[HirItem],
    names: &Interner,
    layouts: &Layouts,
    prefix: &str,
    records: &mut Vec<PrivateLayout>,
) {
    for item in items {
        match &item.kind {
            HirItemKind::Mod(m) if m.vis == Visibility::Public => {
                if let Some(children) = &m.items {
                    visit(
                        children,
                        names,
                        layouts,
                        &format!("{}{}::", prefix, names.resolve(m.name)),
                        records,
                    );
                }
            }
            HirItemKind::Struct(s)
                if s.vis == Visibility::Public && s.generics.params.is_empty() && !s.is_union =>
            {
                let Some(types) = layouts.structs.get(&s.def_id) else {
                    continue;
                };
                let mut slots = Vec::new();
                for (i, (field, ty)) in s.fields.iter().zip(types).enumerate() {
                    if field.vis != Visibility::Public {
                        slots.push((i as u32, layouts.size(ty) as u32));
                    }
                }
                if !slots.is_empty() {
                    records.push(PrivateLayout {
                        path: format!("{}{}", prefix, names.resolve(s.name)),
                        slots,
                    });
                }
            }
            _ => {}
        }
    }
}

pub(super) fn encode(records: &[PrivateLayout], buf: &mut Vec<u8>) {
    buf.extend_from_slice(b"ARCL");
    buf.push(1);
    buf.extend_from_slice(&(records.len() as u32).to_le_bytes());
    for record in records {
        super::write_str32(buf, &record.path);
        buf.extend_from_slice(&(record.slots.len() as u32).to_le_bytes());
        for (index, bytes) in &record.slots {
            buf.extend_from_slice(&index.to_le_bytes());
            buf.extend_from_slice(&bytes.to_le_bytes());
        }
    }
}

pub(super) fn decode(data: &[u8]) -> Option<Vec<PrivateLayout>> {
    fn number(input: &mut &[u8]) -> Option<u32> {
        let (bytes, rest) = input.split_at_checked(4)?;
        *input = rest;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    }
    let mut input = data.strip_prefix(b"ARCL\x01")?;
    let mut records = Vec::new();
    for _ in 0..number(&mut input)? {
        let len = number(&mut input)? as usize;
        let (name, rest) = input.split_at_checked(len)?;
        input = rest;
        let path = core::str::from_utf8(name).ok()?.to_string();
        if path.is_empty() || records.iter().any(|r: &PrivateLayout| r.path == path) {
            return None;
        }
        let mut slots = Vec::new();
        let mut total = 0u32;
        for _ in 0..number(&mut input)? {
            let index = number(&mut input)?;
            let bytes = number(&mut input)?;
            total = total.checked_add(bytes)?;
            if bytes == 0
                || bytes % 8 != 0
                || total > i32::MAX as u32
                || slots.last().is_some_and(|&(i, _)| i >= index)
            {
                return None;
            }
            slots.push((index, bytes));
        }
        if slots.is_empty() {
            return None;
        }
        records.push(PrivateLayout { path, slots });
    }
    input.is_empty().then_some(records)
}

pub(crate) fn apply(
    items: &mut [Item],
    names: &mut Interner,
    records: &[PrivateLayout],
    prefix: &str,
) -> Result<(), String> {
    for item in items {
        match item {
            Item::Mod(m) => {
                if let Some(children) = &mut m.items {
                    let path = format!("{}{}::", prefix, names.resolve(m.name));
                    apply(children, names, records, &path)?;
                }
            }
            Item::Struct(s) => {
                let path = format!("{}{}", prefix, names.resolve(s.name));
                let Some(record) = records.iter().find(|r| r.path == path) else {
                    if s.fields.iter().any(|f| {
                        f.vis == Visibility::Private
                            && (names.resolve(f.name) == "__private"
                                || names.resolve(f.name).parse::<usize>().is_ok()
                                    && matches!(f.ty, Ty::Tuple(ref ts, _) if ts.is_empty()))
                    }) {
                        return Err(format!(
                            "missing private layout for {path}, rebuild dependency"
                        ));
                    }
                    continue;
                };
                // The source interface collapses all private fields into one marker.
                let marker = s
                    .fields
                    .pop()
                    .ok_or_else(|| format!("missing layout marker for {path}"))?;
                if marker.vis != Visibility::Private
                    || !matches!(marker.ty, Ty::Tuple(ref ts, _) if ts.is_empty())
                {
                    return Err(format!("invalid layout marker for {path}"));
                }
                let span = marker.span;
                let tuple = names.resolve(marker.name).parse::<usize>().is_ok();
                for &(index, bytes) in &record.slots {
                    if index as usize > s.fields.len() {
                        return Err(format!("invalid field index for {path}"));
                    }
                    let byte = Ty::Path(Path {
                        segments: vec![PathSegment {
                            ident: names.intern("u8"),
                            args: None,
                        }],
                        span,
                    });
                    let len = Expr::Lit(Literal::Int(bytes as u128), span);
                    s.fields.insert(
                        index as usize,
                        FieldDef {
                            name: names.intern(&format!("<opaque {index}>")),
                            ty: Ty::Array(Box::new(byte), Box::new(len), span),
                            vis: Visibility::Private,
                            attrs: Vec::new(),
                            span,
                        },
                    );
                }
                if tuple {
                    for (i, f) in s.fields.iter_mut().enumerate() {
                        if f.vis == Visibility::Public {
                            f.name = names.intern(&i.to_string());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}
