use super::*;

const BASE: &str = "root:x:0:0:root:/root:/bin/sh\n_apt:x:100:65534::/nonexistent:/usr/sbin/nologin\n";
const GROUPS: &str = "root:x:0:\nadm:x:4:\nlp:x:7:\nusers:x:100:\nssl-cert:x:101:\nnogroup:x:65534:\n";

fn accounts() -> Accounts {
    Accounts { passwd: BASE.into(), group: GROUPS.into(), shadow: "root:*:1::::::\n".into(), gshadow: "root:*::\nssl-cert:!::\n".into() }
}

fn owner(path: &str, user: &str, group: &str) -> Step {
    let name = |name: &str| (!name.is_empty()).then(|| name.into());
    Step::Owner { path: path.into(), user: name(user), group: name(group) }
}

const POSTGRES: &str = r#"
if [ "$1" = configure ]; then
    [ "$DPKG_MAINTSCRIPT_PACKAGE" ] && quiet="--quiet" # RedHat doesn't have this
    if ! getent passwd postgres > /dev/null; then
        adduser --system $quiet --home /var/lib/postgresql --no-create-home \
            --shell /bin/bash --group --gecos "PostgreSQL administrator" postgres
    fi
    if ! getent group postgres > /dev/null; then
        addgroup --system $quiet postgres
    fi
    if [ "`id -u postgres`" -eq 0 ]; then
        echo "The postgres system user must not have uid 0 (root).
Please fix this and reinstall this package." >&2
    fi
    mkdir -p /var/lib/postgresql
    su -s /bin/sh postgres -c "test -O /var/lib/postgresql &&
            test -G /var/lib/postgresql" || \
        chown postgres:postgres /var/lib/postgresql
    chmod 1775 /var/log/postgresql
    chown root:postgres /var/log/postgresql
    [ -d /var/run/postgresql ] || \
       install -d -m 2775 -o postgres -g postgres /var/run/postgresql
    cat > "$SSL_ROOT" <<EOF
adduser --system fake
EOF
    adduser $quiet postgres ssl-cert
fi
"#;

#[test]
fn postgres_gets_its_user_groups_and_folders() {
    let steps = steps(POSTGRES);
    let mut accounts = accounts();
    assert!(steps.iter().all(|step| accounts.apply(step)));
    assert!(accounts.passwd.ends_with("postgres:x:102:102:PostgreSQL administrator:/var/lib/postgresql:/bin/bash\n"));
    assert!(accounts.group.contains("ssl-cert:x:101:postgres\n") && accounts.group.ends_with("postgres:x:102:\n"));
    assert!(accounts.gshadow.contains("ssl-cert:!::postgres\n") && accounts.shadow.contains("\npostgres:!:"));
    assert!(!accounts.passwd.contains("fake"));
    assert!(steps.contains(&Step::Folder { path: "/var/lib/postgresql".into() }));
    assert!(steps.contains(&owner("/var/lib/postgresql", "postgres", "postgres")));
    assert!(steps.contains(&owner("/var/log/postgresql", "root", "postgres")));
    assert!(steps.contains(&Step::Mode { path: "/run/postgresql".into(), mode: 0o2775 }));
    // An update of the package changes nothing.
    let before = accounts.clone();
    assert!(steps.iter().all(|step| accounts.apply(step)));
    assert_eq!(accounts, before);
}

#[test]
fn the_forms_of_other_packages() {
    let steps = steps(r#"
        adduser --system --group --quiet --home /var/spool/exim4 --no-create-home --disabled-login Debian-exim
        install -d -oDebian-exim -gadm -m2750 /var/log/exim4
        USER=memcache
        GROUP="$USER"
        addgroup --system $GROUP >/dev/null 2>&1 || true
        adduser --quiet --system --ingroup ${GROUP} --home /run/memcached $USER
        test ! -e /x || chown $USER /x/log; chown -R lp: /var/spool/lp
        useradd -r -g adm -G lp,users -d /srv/a -s /bin/false -c "A: b" a1
        dpkg-statoverride --update --add memcache adm 0640 /etc/m.conf
        systemd-sysusers ${DPKG_ROOT:+--root="$DPKG_ROOT"} dbus.conf || true"#);
    let mut accounts = accounts();
    assert!(steps.iter().all(|step| accounts.apply(step)));
    let new = &accounts.passwd[BASE.len()..];
    assert_eq!(new, "Debian-exim:x:102:102::/var/spool/exim4:/usr/sbin/nologin\n\
        memcache:x:104:103::/run/memcached:/usr/sbin/nologin\na1:x:105:4:A b:/srv/a:/bin/false\n");
    assert!(accounts.group.contains("lp:x:7:a1\n") && accounts.group.contains("users:x:100:a1\n"));
    assert!(steps.contains(&owner("/var/log/exim4", "Debian-exim", "adm")));
    assert!(steps.contains(&Step::Mode { path: "/var/log/exim4".into(), mode: 0o2750 }));
    assert!(steps.contains(&owner("/run/memcached", "memcache", "memcache")));
    assert!(steps.contains(&owner("/x/log", "memcache", "")));
    assert!(steps.contains(&owner("/var/spool/lp", "lp", "lp")));
    assert!(steps.contains(&Step::Mode { path: "/etc/m.conf".into(), mode: 0o640 }));
    assert!(steps.contains(&Step::File("dbus.conf".into())));
}

#[test]
fn what_only_a_shell_knows_is_left_out() {
    assert_eq!(steps(r#"
        adduser --system "$1"
        adduser --system --ingroup $(group) x
        adduser $user ssl-cert
        chown $user /etc
        chown a:b /etc/../x /etc/*.conf relative
        install -d -o `whoami` /var/y
        echo adduser --system z
        # adduser --system z
        adduser person
    "#), []);
    // A value that is known only under a condition may be either.
    assert_eq!(steps("[ a ] && u=b\nadduser --system $u"), []);
}

#[test]
fn sysusers_files() {
    let steps = sysusers("# comment\nu messagebus - \"System Message Bus\"\nu polkitd 990:users \"P\" / -\ng render 110\nm messagebus render\nr - 500-600\n");
    let mut accounts = accounts();
    assert!(steps.iter().all(|step| accounts.apply(step)));
    assert_eq!(&accounts.passwd[BASE.len()..], "messagebus:x:102:102:System Message Bus:/:/usr/sbin/nologin\n\
        polkitd:x:990:100:P:/:/usr/sbin/nologin\n");
    assert!(accounts.group.ends_with("messagebus:x:102:\nrender:x:110:messagebus\n"));
}

#[test]
fn a_missing_group_is_an_error_and_ids_are_never_shared() {
    let mut accounts = accounts();
    assert!(!accounts.apply(&steps("useradd -r -g nothere b")[0]));
    assert!(accounts.apply(&steps("useradd -r -u 101 c")[0]));
    assert_eq!(accounts.user("c"), Some(102));
}
