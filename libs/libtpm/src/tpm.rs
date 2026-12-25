//! The TPM itself: takes a command, checks who may give it, and answers.
use crate::codes::{alg, handle, rc, tag, Blame, Rc};
use crate::commands::{self, Command, Role};
use crate::crypto::{hash, hmac, same, Drbg, Hasher};
use crate::nv;
use crate::object::{trim, Object};
use crate::pcr::Pcrs;
use crate::public::attr;
use crate::session::{flag, Session, Use};
use crate::state::{Hierarchy, Saved, SEED};
use crate::wire::{Put, Reader};
use alloc::{collections::BTreeMap, vec, vec::Vec};

/// The longest command and the longest answer.
pub const MAX_MESSAGE: usize = 4096;
pub(crate) const MAX_TRANSIENT: usize = 8;

/// A digest that is still being calculated.
#[derive(Clone)]
pub(crate) enum Running {
    Hash(u16, Hasher),
    /// With the key for the outer round.
    Hmac(u16, Hasher, Vec<u8>),
    Event(Vec<(u16, Hasher)>),
}

#[derive(Clone)]
pub(crate) enum Slot {
    Object(Object),
    Sequence(Vec<u8>, Running),
}

pub struct Tpm {
    pub(crate) saved: Saved,
    /// The hierarchy without an owner. New after every start.
    pub(crate) null: Hierarchy,
    pub(crate) pcrs: Pcrs,
    pub(crate) slots: Vec<Option<Slot>>,
    pub(crate) sessions: BTreeMap<u32, Session>,
    /// Sessions that the guest keeps, with the number of the last copy.
    pub(crate) stored: BTreeMap<u32, u64>,
    pub(crate) contexts: u64,
    pub(crate) random: Drbg,
    entropy: fn(&mut [u8]),
    pub(crate) started: bool,
    /// Which hierarchies are switched on: platform, owner, endorsement, and
    /// the places of the platform.
    pub(crate) enabled: [bool; 4],
    /// Milliseconds since the start, and the time of the host behind them.
    pub(crate) time: u64,
    host: Option<u64>,
    recovered: u64,
    pub(crate) dirty: bool,
    /// Objects that disappear as soon as the answer is complete.
    pub(crate) ended: Vec<u32>,
    /// Digests in progress that the guest put aside.
    pub(crate) parked: Vec<(u64, Slot)>,
}

/// What a password or a policy protects.
pub(crate) struct Entity {
    pub auth: Vec<u8>,
    pub policy_alg: u16,
    pub policy: Vec<u8>,
    pub name: Vec<u8>,
    /// Wrong passwords count.
    guarded: bool,
    /// The password alone is enough, for ordinary use and for administration.
    user: bool,
    admin: bool,
}

/// One command while it runs.
pub(crate) struct Call<'a> {
    pub code: u32,
    pub handles: Vec<u32>,
    pub names: Vec<Vec<u8>>,
    pub params: Reader<'a>,
    pub locality: u8,
    /// Handle and parameters of the answer.
    pub handle: u32,
    pub out: Vec<u8>,
    /// Whether a policy session opened the first handle.
    pub by_policy: bool,
}

impl Tpm {
    /// A TPM with the state that `state` returned before. Without one, or if
    /// it is damaged, this is a new TPM; the second value then is false.
    /// `entropy` fills a buffer with bytes that nobody can guess.
    pub fn new(state: Option<&[u8]>, entropy: fn(&mut [u8])) -> (Self, bool) {
        let mut seed = vec![0; 64];
        entropy(&mut seed);
        let mut random = Drbg::new(seed);
        let known = state.and_then(|bytes| Saved::read(bytes).ok());
        let restored = known.is_some();
        let saved = known.unwrap_or_else(|| Saved::new(|count| random.take(count)));
        let mut tpm = Self {
            saved,
            null: Hierarchy::default(),
            pcrs: Pcrs::new(),
            slots: vec![None; MAX_TRANSIENT],
            sessions: BTreeMap::new(),
            stored: BTreeMap::new(),
            contexts: 0,
            random,
            entropy,
            started: false,
            enabled: [true; 4],
            time: 0,
            host: None,
            recovered: 0,
            dirty: !restored,
            ended: Vec::new(),
            parked: Vec::new(),
        };
        tpm.power_on();
        (tpm, restored)
    }

    /// The machine starts again. Nothing volatile remains.
    pub fn power_on(&mut self) {
        self.started = false;
        self.time = 0;
        self.recovered = 0;
        self.null = Hierarchy { seed: self.take(SEED), proof: self.take(SEED), ..Default::default() };
        self.slots = vec![None; MAX_TRANSIENT];
        self.sessions.clear();
        self.stored.clear();
        self.parked.clear();
        self.enabled = [true; 4];
    }

    /// The state to keep, if a command changed it since the last call.
    pub fn changes(&mut self) -> Option<Vec<u8>> {
        core::mem::take(&mut self.dirty).then(|| self.saved.bytes())
    }

    /// Bytes that nobody can guess, always mixed with new ones.
    pub(crate) fn take(&mut self, count: usize) -> Vec<u8> {
        let mut fresh = [0; 32];
        (self.entropy)(&mut fresh);
        let old = self.random.take(64);
        self.random = Drbg::new(hash(alg::SHA512, &[&old, &fresh]));
        self.random.take(count)
    }

    /// Moves the clock on and forgives old mistakes.
    fn pass(&mut self, host: u64) {
        let passed = host.saturating_sub(self.host.unwrap_or(host));
        self.host = Some(host);
        self.time += passed;
        self.saved.clock += passed;
        self.recovered += passed;
        let step = self.saved.guard.recovery as u64 * 1000;
        if step != 0 && self.recovered >= step {
            let count = (self.recovered / step).min(u32::MAX as u64) as u32;
            self.recovered %= step;
            if self.saved.guard.failed != 0 {
                self.saved.guard.failed = self.saved.guard.failed.saturating_sub(count);
                self.dirty = true;
            }
        }
        let wait = self.saved.guard.lockout_recovery as u64 * 1000;
        if self.saved.guard.lockout_blocked && wait != 0 && self.time >= wait {
            self.saved.guard.lockout_blocked = false;
            self.dirty = true;
        }
    }

    /// Carries out one command. `now` is a clock in milliseconds that never
    /// goes back.
    pub fn execute(&mut self, command: &[u8], locality: u8, now: u64) -> Vec<u8> {
        self.pass(now);
        self.run(command, locality).unwrap_or_else(|code| {
            let mut out = Vec::new();
            out.u16(tag::NO_SESSIONS).u32(10).u32(code);
            out
        })
    }

    fn run(&mut self, command: &[u8], locality: u8) -> Rc<Vec<u8>> {
        let mut r = Reader(command);
        let with_sessions = match r.u16().map_err(|_| rc::COMMAND_SIZE)? {
            tag::NO_SESSIONS => false,
            tag::SESSIONS => true,
            _ => return Err(0x1e),
        };
        if command.len() > MAX_MESSAGE || r.u32().map_err(|_| rc::COMMAND_SIZE)? as usize != command.len() {
            return Err(rc::COMMAND_SIZE);
        }
        let code = r.u32().map_err(|_| rc::COMMAND_SIZE)?;
        let entry = commands::find(code).ok_or(rc::COMMAND_CODE)?;
        if !self.started && code != commands::STARTUP {
            return Err(rc::INITIALIZE);
        }

        let mut handles = Vec::new();
        let mut names = Vec::new();
        for number in 1..=entry.handles as u32 {
            let id = r.u32()?;
            names.push(self.name_of(id, number)?);
            handles.push(id);
        }
        let mut uses = if with_sessions { Use::read_list(&mut r)? } else { Vec::new() };
        if uses.len() < entry.roles.len() {
            return Err(rc::AUTH_MISSING);
        }
        let mut params = r.0.to_vec();
        self.authorize(entry, &handles, &names, &mut uses, &mut params, locality)?;

        let by_policy = uses.first().is_some_and(|first| handle::kind(first.handle) == handle::POLICY);
        let mut call = Call {
            code,
            handles,
            names,
            params: Reader(&params),
            locality,
            handle: 0,
            out: Vec::new(),
            by_policy,
        };
        (entry.run)(self, &mut call)?;
        let Call { handle, out, handles, .. } = call;
        let answer = self.answer(entry, &handles, uses, handle, out);
        for id in core::mem::take(&mut self.ended) {
            if let Some(slot) = self.slots.get_mut((id & 0xff_ffff) as usize) {
                *slot = None;
            }
        }
        answer
    }

    /// The name of anything that a handle can stand for.
    fn name_of(&self, id: u32, number: u32) -> Rc<Vec<u8>> {
        let missing = rc::REFERENCE_H0 + number - 1;
        match handle::kind(id) {
            handle::TRANSIENT => match self.slot(id).ok_or(missing)? {
                Slot::Object(object) => Ok(object.name.clone()),
                Slot::Sequence(..) => Ok(Vec::new()),
            },
            handle::PERSISTENT => self.object(id).map(|object| object.name.clone()).handle(number),
            handle::NV => self.place(id).map(|place| place.public.name()).handle(number),
            handle::HMAC | handle::POLICY if !self.sessions.contains_key(&id) => {
                // A session that the guest keeps can still be removed.
                if self.stored.contains_key(&id) { Ok(id.to_be_bytes().to_vec()) } else { Err(missing) }
            }
            _ => Ok(id.to_be_bytes().to_vec()),
        }
    }

    pub(crate) fn slot(&self, id: u32) -> Option<&Slot> {
        self.slots.get((id & 0xff_ffff) as usize)?.as_ref()
    }

    /// A loaded key or one that stays in the TPM.
    pub(crate) fn object(&self, id: u32) -> Rc<&Object> {
        match handle::kind(id) {
            handle::TRANSIENT => match self.slot(id) {
                Some(Slot::Object(object)) => Ok(object),
                _ => Err(rc::HANDLE),
            },
            handle::PERSISTENT => {
                let object = self.saved.objects.get(&id).ok_or(rc::HANDLE)?;
                if self.is_enabled(object.hierarchy) { Ok(object) } else { Err(rc::HANDLE) }
            }
            _ => Err(rc::HANDLE),
        }
    }

    pub(crate) fn place(&self, index: u32) -> Rc<&nv::Place> {
        let place = self.saved.places.get(&index).ok_or(rc::HANDLE)?;
        let on = if place.public.has(nv::attr::PLATFORMCREATE) { self.enabled[3] } else { self.enabled[1] };
        if on { Ok(place) } else { Err(rc::HANDLE) }
    }

    pub(crate) fn is_enabled(&self, hierarchy: u32) -> bool {
        match hierarchy {
            handle::PLATFORM => self.enabled[0],
            handle::OWNER => self.enabled[1],
            handle::ENDORSEMENT => self.enabled[2],
            _ => true,
        }
    }

    /// Keeps an object or a sequence under a new handle.
    pub(crate) fn keep(&mut self, slot: Slot) -> Rc<u32> {
        let free = self.slots.iter().position(Option::is_none).ok_or(rc::OBJECT_MEMORY)?;
        self.slots[free] = Some(slot);
        Ok(handle::TRANSIENT + free as u32)
    }

    pub(crate) fn hierarchy(&self, id: u32) -> Rc<&Hierarchy> {
        if id == handle::NULL {
            return Ok(&self.null);
        }
        if !self.is_enabled(id) {
            return Err(rc::HIERARCHY);
        }
        self.saved.hierarchy(id)
    }

    pub(crate) fn entity(&self, id: u32, role: Role) -> Rc<Entity> {
        let open = |auth: &[u8], name: Vec<u8>| Entity {
            auth: auth.to_vec(),
            policy_alg: alg::NULL,
            policy: Vec::new(),
            name,
            guarded: false,
            user: true,
            admin: true,
        };
        match handle::kind(id) {
            0 if id < crate::pcr::COUNT as u32 => Ok(open(&[], id.to_be_bytes().to_vec())),
            0x4000_0000 => {
                let own = self.hierarchy(id).map_err(|_| rc::VALUE)?;
                Ok(Entity {
                    policy_alg: own.policy_alg,
                    policy: own.policy.clone(),
                    ..open(&own.auth, id.to_be_bytes().to_vec())
                })
            }
            handle::NV => {
                let place = self.place(id)?;
                let public = &place.public;
                let writes = role == Role::NvWrite;
                let bit = if writes { nv::attr::AUTHWRITE } else { nv::attr::AUTHREAD };
                Ok(Entity {
                    policy_alg: public.name_alg,
                    policy: public.policy.clone(),
                    guarded: !public.has(nv::attr::NO_DA),
                    user: public.has(bit) || role == Role::User,
                    admin: false,
                    ..open(&place.auth, public.name())
                })
            }
            handle::TRANSIENT | handle::PERSISTENT => {
                if let Some(Slot::Sequence(auth, _)) = self.slot(id).filter(|_| id >> 24 == 0x80) {
                    return Ok(open(auth, Vec::new()));
                }
                let object = self.object(id)?;
                object.secret().map_err(|_| rc::AUTH_UNAVAILABLE)?;
                let public = &object.public;
                Ok(Entity {
                    policy_alg: public.name_alg,
                    policy: public.policy.clone(),
                    guarded: !public.has(attr::NO_DA) && object.hierarchy != handle::NULL,
                    user: public.has(attr::USER_WITH_AUTH),
                    admin: !public.has(attr::ADMIN_WITH_POLICY),
                    ..open(object.auth(), object.name.clone())
                })
            }
            _ => Err(rc::VALUE),
        }
    }

    /// Checks all sessions of a command and decrypts its first parameter.
    fn authorize(
        &mut self, entry: &Command, handles: &[u32], names: &[Vec<u8>], uses: &mut [Use],
        params: &mut [u8], locality: u8,
    ) -> Rc<()> {
        let pick = |uses: &[Use], bit: u8| uses.iter().position(|entry| entry.flags & bit != 0);
        let (decrypt, encrypt) = (pick(uses, flag::DECRYPT), pick(uses, flag::ENCRYPT));
        for at in 0..uses.len() {
            let number = at as u32 + 1;
            let entity = match entry.roles.get(at) {
                Some(role) => Some((self.entity(handles[at], *role).handle(number)?, *role)),
                None => None,
            };
            self.check(entry, names, uses, at, entity, (decrypt, encrypt), params, locality)?;
        }
        if let Some(at) = decrypt {
            let number = at as u32 + 1;
            if !entry.hides_input {
                return Err(rc::ATTRIBUTES).session(number);
            }
            let session = self.sessions.get(&uses[at].handle).ok_or(rc::HANDLE).session(number)?;
            let auth = uses[at].auth.as_deref().unwrap_or(&[]);
            let count = Reader(params).u16()? as usize;
            let data = params.get_mut(2..2 + count).ok_or(rc::INSUFFICIENT)?;
            session.conceal(false, auth, &uses[at].nonce, &session.nonce, data).session(number)?;
        }
        if let Some(at) = encrypt {
            let known = self.sessions.get(&uses[at].handle).is_some_and(|one| one.symmetric.bits != 0);
            if !entry.hides_output || !known {
                return Err(rc::ATTRIBUTES).session(at as u32 + 1);
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn check(
        &mut self, entry: &Command, names: &[Vec<u8>], uses: &mut [Use], at: usize,
        entity: Option<(Entity, Role)>, hidden: (Option<usize>, Option<usize>), params: &[u8], locality: u8,
    ) -> Rc<()> {
        let number = at as u32 + 1;
        let used = &uses[at];
        let kind = handle::kind(used.handle);
        if used.handle == handle::PASSWORD {
            let (entity, role) = entity.ok_or(rc::HANDLE).session(number)?;
            if used.flags & !flag::CONTINUE != 0 {
                return Err(rc::ATTRIBUTES).session(number);
            }
            by_password(&entity, role)?;
            self.blocked(&entity)?;
            let right = same(&trim(&used.proof), &entity.auth);
            return self.judge(&entity, right, number);
        }
        if used.flags & (flag::AUDIT | flag::AUDIT_EXCLUSIVE | flag::AUDIT_RESET) != 0 {
            // There is no record of commands.
            return Err(rc::ATTRIBUTES).session(number);
        }
        let session = self.sessions.get(&used.handle).ok_or(rc::REFERENCE_S0 + at as u32)?;
        if kind != handle::HMAC && kind != handle::POLICY {
            return Err(rc::HANDLE).session(number);
        }

        let mut secret = Vec::new();
        let mut keyed = false;
        let mut plain = false;
        let digest = |alg: u16| {
            let mut parts: Vec<&[u8]> = vec![&[]];
            let code = entry.code.to_be_bytes();
            parts[0] = &code;
            parts.extend(names.iter().map(Vec::as_slice));
            parts.push(params);
            hash(alg, &parts)
        };
        if let Some((entity, role)) = &entity {
            match &session.policy {
                Some(policy) => {
                    if session.trial {
                        return Err(rc::ATTRIBUTES).session(number);
                    }
                    let all_names = hash(session.hash, &names.iter().map(Vec::as_slice).collect::<Vec<_>>());
                    let met = policy.digest == entity.policy
                        && session.hash == entity.policy_alg
                        && policy.command.is_none_or(|code| code == entry.code)
                        && (policy.command.is_some() || !matches!(role, Role::Admin | Role::Duplicate))
                        && (policy.parameters.is_empty() || policy.parameters == digest(session.hash))
                        && (policy.names.is_empty() || policy.names == all_names)
                        && (policy.template.is_empty() || commands::uses_template(entry.code, params, session.hash) == policy.template);
                    if !met {
                        return Err(rc::POLICY_FAIL).session(number);
                    }
                    if policy.registers.is_some_and(|changes| changes != self.pcrs.changes) {
                        return Err(rc::PCR_CHANGED);
                    }
                    if policy.expires != 0 && policy.expires < self.time {
                        return Err(rc::EXPIRED).session(number);
                    }
                    if !fits_locality(policy.locality, locality) {
                        return Err(rc::LOCALITY);
                    }
                    if let Some(written) = policy.written {
                        let place = names.len().checked_sub(1).and_then(|_| self.nv_of(uses, names));
                        if place != Some(written) {
                            return Err(rc::POLICY_FAIL).session(number);
                        }
                    }
                    keyed = policy.auth_value;
                    plain = policy.password;
                }
                None => {
                    by_password(entity, *role)?;
                    keyed = session.bound != Session::bind_value(&entity.name, &entity.auth)
                        || session.bound.is_empty();
                }
            }
            if keyed || plain || session.policy.is_none() {
                self.blocked(entity)?;
            }
            secret = entity.auth.clone();
        }
        let right = if plain {
            same(&trim(&used.proof), &secret)
        } else {
            let auth: &[u8] = if keyed { &secret } else { &[] };
            if session.policy.is_some() && session.key.is_empty() && !keyed && used.proof.is_empty() {
                true
            } else {
                // The first session also covers those that hide parameters.
                let mut nonces: Vec<&[u8]> = vec![&used.nonce, &session.nonce];
                if at == 0 {
                    let other = |hidden: Option<usize>| hidden.filter(|other| *other != 0);
                    let first = other(hidden.0);
                    let second = other(hidden.1).filter(|other| Some(*other) != first);
                    for other in [first, second].into_iter().flatten() {
                        if let Some(session) = self.sessions.get(&uses[other].handle) {
                            nonces.push(&session.nonce);
                        }
                    }
                }
                same(&used.proof, &session.proof(auth, &digest(session.hash), &nonces, used.flags))
            }
        };
        let open = entity.is_some();
        match entity {
            Some((entity, _)) => self.judge(&entity, right, number)?,
            None if !right => return Err(rc::AUTH_FAIL).session(number),
            None => {}
        }
        uses[at].auth = open.then_some(secret);
        uses[at].keyed = keyed;
        Ok(())
    }

    /// Whether the place that a command names was written before.
    fn nv_of(&self, _uses: &[Use], names: &[Vec<u8>]) -> Option<bool> {
        let place = self.saved.places.values().find(|place| names.contains(&place.public.name()))?;
        Some(place.public.has(nv::attr::WRITTEN))
    }

    fn blocked(&self, entity: &Entity) -> Rc<()> {
        let guard = &self.saved.guard;
        let lockout = entity.name == handle::LOCKOUT.to_be_bytes();
        if entity.guarded && guard.failed >= guard.limit || lockout && guard.lockout_blocked {
            return Err(rc::LOCKOUT);
        }
        Ok(())
    }

    fn judge(&mut self, entity: &Entity, right: bool, number: u32) -> Rc<()> {
        if right {
            return Ok(());
        }
        if entity.name == handle::LOCKOUT.to_be_bytes() {
            self.saved.guard.lockout_blocked = true;
        } else if entity.guarded {
            self.saved.guard.failed = self.saved.guard.failed.saturating_add(1);
        } else {
            return Err(rc::BAD_AUTH).session(number);
        }
        self.dirty = true;
        Err(rc::AUTH_FAIL).session(number)
    }

    /// Builds the answer and proves to the guest that it is genuine.
    fn answer(
        &mut self, entry: &Command, handles: &[u32], mut uses: Vec<Use>, handle: u32, mut params: Vec<u8>,
    ) -> Rc<Vec<u8>> {
        let mut out = Vec::with_capacity(params.len() + 256);
        out.u16(if uses.is_empty() { tag::NO_SESSIONS } else { tag::SESSIONS }).u32(0).u32(0);
        if entry.answers_handle {
            out.u32(handle);
        }
        if uses.is_empty() {
            out.raw(&params);
        } else {
            for (at, used) in uses.iter_mut().enumerate() {
                // The command may have changed the password.
                if let (Some(auth), Some(role)) = (&mut used.auth, entry.roles.get(at)) {
                    if let Ok(entity) = self.entity(handles[at], *role) {
                        if *auth != entity.auth && !used.keyed {
                            let policy = handle::kind(used.handle) == handle::POLICY;
                            used.keyed = !policy;
                        }
                        *auth = entity.auth;
                    }
                }
                if let Some(size) = self.sessions.get(&used.handle).map(|session| session.nonce.len()) {
                    let nonce = self.take(size);
                    if let Some(session) = self.sessions.get_mut(&used.handle) {
                        session.nonce = nonce;
                    }
                }
            }
            if let Some(used) = uses.iter().find(|used| used.flags & flag::ENCRYPT != 0) {
                if let Some(session) = self.sessions.get(&used.handle) {
                    let auth = used.auth.as_deref().unwrap_or(&[]);
                    let count = Reader(&params).u16()? as usize;
                    let data = params.get_mut(2..2 + count).ok_or(rc::SIZE)?;
                    session.conceal(true, auth, &session.nonce, &used.nonce, data)?;
                }
            }
            out.u32(params.len() as u32).raw(&params);
            for used in &uses {
                let Some(session) = self.sessions.get_mut(&used.handle) else {
                    // A password, or a session that the command removed.
                    out.u16(0).u8(flag::CONTINUE).u16(0);
                    continue;
                };
                let code = entry.code.to_be_bytes();
                let digest = hash(session.hash, &[&[0; 4], &code, &params]);
                let auth: &[u8] = match &used.auth {
                    Some(auth) if used.keyed => auth,
                    _ => &[],
                };
                let proof = if session.key.is_empty() && used.proof.is_empty() {
                    Vec::new()
                } else {
                    session.proof(auth, &digest, &[&session.nonce, &used.nonce], used.flags)
                };
                out.sized(&session.nonce).u8(used.flags).sized(&proof);
                // A policy opens something once and then starts over.
                if used.auth.is_some() {
                    session.restart();
                }
                if used.flags & flag::CONTINUE == 0 {
                    self.sessions.remove(&used.handle);
                }
            }
        }
        let size = (out.len() as u32).to_be_bytes();
        out[2..6].copy_from_slice(&size);
        Ok(out)
    }

    /// A proof that only this TPM can make and check.
    pub(crate) fn ticket(&self, tag: u16, hierarchy: u32, parts: &[&[u8]]) -> Vec<u8> {
        let Ok(own) = self.hierarchy(hierarchy) else { return Vec::new() };
        let tag = tag.to_be_bytes();
        let mut all: Vec<&[u8]> = vec![&tag];
        all.extend_from_slice(parts);
        hmac(alg::SHA256, &own.proof, &all)
    }
}

fn by_password(entity: &Entity, role: Role) -> Rc<()> {
    let enough = match role {
        Role::User | Role::NvRead | Role::NvWrite => entity.user,
        Role::Admin => entity.admin,
        Role::Duplicate => false,
    };
    if enough { Ok(()) } else if matches!(role, Role::NvRead | Role::NvWrite) { Err(rc::NV_AUTHORIZATION) } else { Err(rc::AUTH_UNAVAILABLE) }
}

/// Small numbers are a bit for each locality, others stand for themselves.
fn fits_locality(wanted: u8, locality: u8) -> bool {
    match wanted {
        0 => true,
        1..=31 => locality < 5 && wanted >> locality & 1 != 0,
        _ => wanted == locality,
    }
}
