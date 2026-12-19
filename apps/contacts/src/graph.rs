// SPDX-License-Identifier: MIT
//! Mapping and deduplication for the read-only, in-memory Graph address book.
use alloc::{collections::BTreeSet, format, string::String, vec::Vec};
use anyos_std::json::Value;
use libvcard::{
    model::{lower, normalize_phone},
    Contact, Labeled,
};

pub const ENDPOINT: &str = "https://graph.microsoft.com/v1.0/me/contacts";
pub const QUERY: &str = "?$top=100&$select=id,displayName,givenName,surname,companyName,jobTitle,emailAddresses,businessPhones,homePhones,mobilePhone";

pub fn remote(c: &Contact) -> bool {
    c.book.starts_with("entra:") && c.id.starts_with("entra:")
}

fn field(v: &Value) -> String {
    v.as_str()
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(512)
        .collect()
}

fn push(out: &mut Vec<Labeled>, key: &str, value: String) {
    if !value.is_empty() && !out.iter().any(|e| e.value.eq_ignore_ascii_case(&value)) {
        out.push(Labeled::new(key, &value));
    }
}

pub fn page(account: &str, body: &str, contacts: &mut Vec<Contact>) -> Result<Option<String>, ()> {
    let v = Value::parse(body).map_err(|_| ())?;
    let next = match &v["@odata.nextLink"] {
        Value::Null => None,
        Value::String(url)
            if url
                .strip_prefix(ENDPOINT)
                .is_some_and(|s| s.starts_with('?'))
                && !url.chars().any(|c| c.is_control() || c.is_whitespace()) =>
        {
            Some(url.clone())
        }
        _ => return Err(()),
    };
    let entries = v["value"].as_array().ok_or(())?;
    if entries.len() > 500 || contacts.len() + entries.len() > 10000 {
        return Err(());
    }
    for entry in entries {
        let id = field(&entry["id"]);
        if id.is_empty() {
            continue;
        }
        let mut c = Contact {
            id: format!("entra:{account}:{id}"),
            book: format!("entra:{account}"),
            given: field(&entry["givenName"]),
            family: field(&entry["surname"]),
            display_name: field(&entry["displayName"]),
            org: field(&entry["companyName"]),
            title: field(&entry["jobTitle"]),
            ..Contact::default()
        };
        if let Some(addresses) = entry["emailAddresses"].as_array() {
            for addr in addresses.iter().take(16) {
                push(&mut c.emails, "work", field(&addr["address"]));
            }
        }
        push(&mut c.phones, "cell", field(&entry["mobilePhone"]));
        for (attr, key) in [("businessPhones", "work"), ("homePhones", "home")] {
            if let Some(phones) = entry[attr].as_array() {
                for phone in phones.iter().take(16) {
                    push(&mut c.phones, key, field(phone));
                }
            }
        }
        contacts.push(c);
    }
    Ok(next)
}

/// Local contacts always win. Do not combine different people just because
/// they share a display name or company switchboard.
pub fn merge(local: &mut Vec<Contact>, incoming: &[Contact]) {
    local.retain(|c| !remote(c));
    if incoming.is_empty() {
        return;
    }
    let mut ids = BTreeSet::new();
    let mut email = BTreeSet::new();
    let mut phone = BTreeSet::new();
    let n = local.len();
    let mut extra = Vec::new();
    for (i, c) in local.iter().chain(incoming).enumerate() {
        let fresh = ids.insert(c.id.clone());
        let addresses = c
            .emails
            .iter()
            .map(|a| lower(a.value.trim()))
            .filter(|v| !v.is_empty());
        let numbers = c
            .phones
            .iter()
            .map(|a| normalize_phone(&a.value))
            .filter(|n| n.len() >= 7);
        let duplicate = !fresh
            || addresses.clone().any(|a| email.contains(&a))
            || (c.emails.is_empty() && numbers.clone().any(|a| phone.contains(&a)));
        if i >= n && !duplicate {
            extra.push(c.clone());
        }
        email.extend(addresses);
        phone.extend(numbers);
    }
    local.extend(extra);
    local.sort_by_cached_key(Contact::sort_key);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read_and_revoke() {
        let mut cloud = Vec::new();
        page("a",r#"{"value":[{"id":"1","givenName":"Sample","surname":"One","emailAddresses":[{"address":"SAMPLE@example.invalid"}],"mobilePhone":"+1234567890"},{"id":"2","displayName":"Sample Two"}]}"#,&mut cloud).unwrap();
        assert_eq!(cloud[0].display(), "Sample One");
        assert_eq!(cloud[0].phones[0].label, "cell");
        let mut book = vec![];
        merge(&mut book, &cloud);
        merge(&mut book, &cloud);
        assert_eq!(book.len(), 2);
        merge(&mut book, &[]);
        assert!(book.is_empty());
    }
    #[test]
    fn preserve_local_and_suppress_duplicates() {
        let mut cloud = Vec::new();
        page("a",r#"{"value":[{"id":"1","emailAddresses":[{"address":"SAMPLE@example.invalid"}]},{"id":"1"},{"id":"2","homePhones":["+1234567890"]}]}"#,&mut cloud).unwrap();
        let mut original = Contact::new("Example", "Local");
        original
            .emails
            .push(Labeled::new("home", "sample@example.invalid"));
        original.phones.push(Labeled::new("work", "+1 234 567 890"));
        let mut list = vec![original.clone()];
        merge(&mut list, &cloud);
        assert_eq!(list, vec![original]);
    }
    #[test]
    fn next_link_is_restricted() {
        let mut cloud = Vec::new();
        let ok = format!(r#"{{"value":[],"@odata.nextLink":"{ENDPOINT}?$skip=10"}}"#);
        assert!(page("a", &ok, &mut cloud).unwrap().is_some());
        assert!(page(
            "a",
            r#"{"value":[],"@odata.nextLink":"https://other.invalid/contacts"}"#,
            &mut cloud
        )
        .is_err());
        assert!(page("a", r#"{"error":"denied"}"#, &mut cloud).is_err());
    }
}
