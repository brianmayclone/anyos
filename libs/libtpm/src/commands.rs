//! All commands with what they need, one module for each area.
use crate::codes::Rc;
use crate::crypto::hash;
use crate::tpm::{Call, Tpm};
use crate::wire::Reader;
use alloc::vec::Vec;

mod attest;
mod basic;
mod capability;
mod context;
mod crypt;
mod digest;
mod nv;
mod object;
mod owner;
mod policy;

pub(crate) const STARTUP: u32 = 0x144;

/// Why an entity has to agree to a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    User,
    Admin,
    Duplicate,
    NvRead,
    NvWrite,
}

pub(crate) struct Command {
    pub code: u32,
    /// Handles in the command. The first ones need the listed agreement.
    pub handles: u8,
    pub roles: &'static [Role],
    pub answers_handle: bool,
    /// Whether the first parameter can travel encrypted.
    pub hides_input: bool,
    pub hides_output: bool,
    /// Bits for the list of commands: writes, takes long, removes objects.
    pub traits: u32,
    pub run: fn(&mut Tpm, &mut Call) -> Rc<()>,
}

const NV: u32 = 1 << 22;
const LONG: u32 = 1 << 23;
const FLUSH: u32 = 1 << 24;

/// `code: handles [roles] options => function`. The options are `i` and `o`
/// for hidden parameters, `h` for a handle in the answer, and the traits.
macro_rules! commands {
    ($($code:literal: $handles:literal [$($role:ident)*] $options:literal $traits:expr => $run:path;)*) => {
        &[$(Command {
            code: $code,
            handles: $handles,
            roles: &[$(Role::$role),*],
            answers_handle: has($options, b'h'),
            hides_input: has($options, b'i'),
            hides_output: has($options, b'o'),
            traits: $traits,
            run: $run,
        }),*]
    };
}

const fn has(options: &str, wanted: u8) -> bool {
    let bytes = options.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == wanted {
            return true;
        }
        at += 1;
    }
    false
}

/// In the order of their codes, as the list of commands needs them.
static COMMANDS: &[Command] = commands! {
    0x11f: 2 [Admin User] "" NV => nv::undefine_special;
    0x120: 2 [User] "" NV => object::evict_control;
    0x121: 1 [User] "" NV => owner::control;
    0x122: 2 [User] "" NV => nv::undefine;
    0x124: 1 [User] "" NV => owner::change_eps;
    0x125: 1 [User] "" NV => owner::change_pps;
    0x126: 1 [User] "" NV => owner::clear;
    0x127: 1 [User] "" NV => owner::clear_control;
    0x128: 1 [User] "" NV => owner::set_clock;
    0x129: 1 [User] "i" NV => owner::change_auth;
    0x12a: 1 [User] "i" NV => nv::define;
    0x12e: 1 [User] "i" NV => owner::set_policy;
    0x131: 1 [User] "ioh" LONG => object::create_primary;
    0x132: 1 [User] "" NV => nv::global_write_lock;
    0x134: 2 [NvWrite] "" NV => nv::increment;
    0x135: 2 [NvWrite] "" NV => nv::set_bits;
    0x136: 2 [NvWrite] "i" NV => nv::extend;
    0x137: 2 [NvWrite] "i" NV => nv::write;
    0x138: 2 [NvWrite] "" NV => nv::write_lock;
    0x139: 1 [User] "" NV => owner::reset_guard;
    0x13a: 1 [User] "" NV => owner::set_guard;
    0x13b: 1 [Admin] "i" NV => nv::change_auth;
    0x13c: 1 [User] "" NV => digest::pcr_event;
    0x13d: 1 [User] "" NV => digest::pcr_reset;
    0x13e: 1 [User] "io" FLUSH => digest::sequence_complete;
    0x142: 0 [] "" NV => basic::incremental_self_test;
    0x143: 0 [] "" NV => basic::self_test;
    0x144: 0 [] "" NV => basic::startup;
    0x145: 0 [] "" NV => basic::shutdown;
    0x146: 0 [] "i" NV => basic::stir_random;
    0x147: 2 [Admin User] "io" 0 => crypt::activate_credential;
    0x148: 2 [Admin User] "io" 0 => attest::certify;
    0x149: 3 [NvRead] "i" 0 => policy::nv;
    0x14a: 2 [User] "io" 0 => attest::certify_creation;
    0x14b: 2 [Duplicate] "io" 0 => object::duplicate;
    0x14c: 2 [User User] "io" 0 => attest::get_time;
    0x14e: 2 [NvRead] "o" 0 => nv::read;
    0x14f: 2 [NvRead] "" NV => nv::read_lock;
    0x150: 2 [Admin] "io" 0 => object::change_auth;
    0x151: 2 [User] "io" 0 => policy::secret;
    0x153: 1 [User] "io" LONG => object::create;
    0x154: 1 [User] "io" 0 => crypt::ecdh_zgen;
    0x155: 1 [User] "io" 0 => digest::hmac_data;
    0x156: 1 [User] "io" 0 => object::import;
    0x157: 1 [User] "ioh" 0 => object::load;
    0x158: 1 [User] "io" 0 => attest::quote;
    0x159: 1 [User] "io" 0 => crypt::decrypt_rsa;
    0x15b: 1 [User] "ih" 0 => digest::hmac_start;
    0x15c: 1 [User] "i" 0 => digest::sequence_update;
    0x15d: 1 [User] "i" 0 => crypt::sign;
    0x15e: 1 [User] "o" 0 => object::unseal;
    0x160: 2 [] "io" 0 => policy::signed;
    0x161: 0 [] "h" 0 => context::load;
    0x162: 1 [] "" 0 => context::save;
    0x163: 1 [] "o" 0 => crypt::ecdh_keygen;
    0x164: 1 [User] "o" 0 => crypt::encrypt_decrypt;
    0x165: 0 [] "" 0 => context::flush;
    0x167: 0 [] "ioh" 0 => object::load_external;
    0x168: 1 [] "io" 0 => crypt::make_credential;
    0x169: 1 [] "o" 0 => nv::read_public;
    0x16a: 1 [] "i" 0 => policy::authorize;
    0x16b: 1 [] "" 0 => policy::auth_value;
    0x16c: 1 [] "" 0 => policy::command_code;
    0x16d: 1 [] "i" 0 => policy::counter_timer;
    0x16e: 1 [] "i" 0 => policy::parameters;
    0x16f: 1 [] "" 0 => policy::locality;
    0x170: 1 [] "i" 0 => policy::names;
    0x171: 1 [] "" 0 => policy::or;
    0x172: 1 [] "i" 0 => policy::ticket;
    0x173: 1 [] "o" 0 => object::read_public;
    0x174: 1 [] "io" 0 => crypt::encrypt_rsa;
    0x176: 2 [] "ioh" 0 => context::start_session;
    0x177: 1 [] "i" 0 => crypt::verify_signature;
    0x178: 0 [] "" 0 => crypt::ecc_parameters;
    0x17a: 0 [] "" 0 => capability::get_capability;
    0x17b: 0 [] "o" 0 => basic::get_random;
    0x17c: 0 [] "o" 0 => basic::get_test_result;
    0x17d: 0 [] "io" 0 => digest::hash_data;
    0x17e: 0 [] "" 0 => digest::pcr_read;
    0x17f: 1 [] "i" 0 => policy::registers;
    0x180: 1 [] "" 0 => policy::restart;
    0x181: 0 [] "" 0 => basic::read_clock;
    0x182: 1 [User] "" NV => digest::pcr_extend;
    0x184: 3 [User NvRead] "io" 0 => attest::nv_certify;
    0x185: 2 [User User] "i" NV | FLUSH => digest::event_sequence_complete;
    0x186: 0 [] "ih" 0 => digest::hash_sequence_start;
    0x188: 1 [] "i" 0 => policy::duplication;
    0x189: 1 [] "o" 0 => policy::digest;
    0x18a: 0 [] "" 0 => crypt::test_parms;
    0x18c: 1 [] "" 0 => policy::password;
    0x18f: 1 [] "" 0 => policy::written;
    0x190: 1 [] "i" 0 => policy::template;
    0x191: 1 [User] "ioh" LONG => object::create_loaded;
    0x193: 1 [User] "io" 0 => crypt::encrypt_decrypt2;
};

pub(crate) fn find(code: u32) -> Option<&'static Command> {
    COMMANDS.iter().find(|command| command.code == code)
}

/// The digest of the template in a command that creates an object.
pub(crate) fn uses_template(code: u32, params: &[u8], alg: u16) -> Vec<u8> {
    // CreatePrimary, Create and CreateLoaded have secret data in front.
    if !matches!(code, 0x131 | 0x153 | 0x191) {
        return Vec::new();
    }
    let mut r = Reader(params);
    match r.sized().and_then(|_| r.sized()) {
        Ok(template) => hash(alg, &[template]),
        Err(_) => Vec::new(),
    }
}
