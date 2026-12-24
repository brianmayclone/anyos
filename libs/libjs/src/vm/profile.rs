// SPDX-License-Identifier: MIT
//! Optional per-VM dispatch counters. Counts actual dispatches, including
//! reentry across calls and returns. Fused tails do not dispatch. Keep
//! profiling off for timings and use the same test to collect counts.

use crate::bytecode::Op;
use alloc::{vec, vec::Vec};

macro_rules! opcodes {
    ($($name:ident),* $(,)?) => {
        enum Kind { $($name,)* }
        const NAMES: &[&str] = &[$(stringify!($name),)*];

        fn index(op: Op) -> usize {
            match op {
                $(Op::$name { .. } => Kind::$name as usize,)*
            }
        }
    };
}

// The match above also checks that a new opcode is represented here.
opcodes! {
    LoadConst, LoadEmpty, LoadUndefined, LoadNull, LoadTrue, LoadFalse, Pop, Dup, DupPair,
    LoadLocal, LoadUpdateLocal, InitLocal, BindImport, DefineExport, StoreLocal, LoadGlobal, LoadName, LoadGlobalSafe,
    LoadNameSafe, LoadNameThis, StoreGlobal, StoreGlobalDirect, StoreName, LoadUpvalue, LoadMethodUpvalue, LoadMethodLocal,
    StoreUpvalue, Add, Sub, Mul, Div, Mod, Exp, Neg, Pos, BitAnd, BitOr, BitXor, BitNot, Shl,
    Shr, UShr, Eq, Ne, StrictEq, StrictNe, Lt, Le, Gt, Ge, Not, Jump, JumpIfTrue, JumpIfFalse,
    JumpIfNullish, Call, CallMethod, Return, Closure, GetProp, SetProp, GetPropNamed,
    SetPropNamed, NewObject, NewLiteral, NewArray, New, NewSpread, Typeof, Void, Delete, InstanceOf, In,
    ToPropertyKey, GetIterator, IterNext, IterCollectRest, IteratorClose, TryCatch, TryEnd,
    Throw, Update, LoadThis, Spread, ObjectSpread, ArrayPush, LoadArgsArray,
    LoadArgumentsObject, CallSpread, CallMethodSpread, LoadSelf, GeneratorStart, Debugger,
    Await, AsyncIteration, Yield, YieldDelegate, GetForInIterator, ForInNext, EnterWith, LeaveWith,
    DeleteName, DeclareGlobal, Nop, ObjectRest, NewRegExp, DefineGetter, DefineGetterComputed,
    DefineSetter, DefineSetterComputed, DefineMethod, DefineField, CloneLocal, ResetLocal, NewTarget, ToText,
    SuperCall, SuperCallSpread, SetSuperClass, RequireObjectCoercible, CheckInitialized, ThrowConstant,
}

pub struct DispatchProfile {
    counts: Vec<u64>,
    last: Option<usize>,
    pub dispatches: u64,
}

impl Default for DispatchProfile {
    fn default() -> Self {
        Self {
            counts: vec![0; NAMES.len() * NAMES.len()],
            last: None,
            dispatches: 0,
        }
    }
}

impl DispatchProfile {
    #[inline]
    pub(super) fn record(&mut self, op: Op) {
        let current = index(op);
        if let Some(prev) = self.last {
            let count = &mut self.counts[prev * NAMES.len() + current];
            *count = count.saturating_add(1);
        }
        self.last = Some(current);
        self.dispatches = self.dispatches.saturating_add(1);
    }

    /// The nonzero adjacent dispatch pairs, most frequent first.
    pub fn pairs(&self) -> Vec<(&'static str, &'static str, u64)> {
        let mut pairs = Vec::new();
        for (i, &count) in self.counts.iter().enumerate() {
            if count > 0 {
                pairs.push((NAMES[i / NAMES.len()], NAMES[i % NAMES.len()], count));
            }
        }
        pairs.sort_unstable_by_key(|&(a, b, count)| (core::cmp::Reverse(count), a, b));
        pairs
    }
}
