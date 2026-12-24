// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Exchange Web Services (EWS) mail backend (SOAP over HTTPS).
//!
//! Works with Exchange Online (OAuth2, scope `EWS.AccessAsUser.All`) and with
//! on-premise servers (HTTP Basic). NTLM / Kerberos are not supported.
//!
//! Messages are transferred as complete RFC 822 sources
//! (`IncludeMimeContent` / `MimeContent`), so the local cache looks exactly
//! like the one of an IMAP account.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::xml::{Document, Element};

use super::exchange::{auth_header, http, xml_escape, Backend, RemoteFolder, RemoteMsg};
use super::imap::SpecialUse;
use crate::mail::base64;
use crate::storage::account::Account;

const ONLINE_ENDPOINT: &str = "https://outlook.office365.com/EWS/Exchange.asmx";
/// Items requested per FindItem page.
const PAGE: u32 = 100;

/// Distinguished folder id, local name, special use.
const WELL_KNOWN: [(&str, &str, SpecialUse); 6] = [
    ("inbox", "INBOX", SpecialUse::Inbox),
    ("sentitems", "Sent", SpecialUse::Sent),
    ("drafts", "Drafts", SpecialUse::Drafts),
    ("deleteditems", "Trash", SpecialUse::Trash),
    ("junkemail", "Spam", SpecialUse::Spam),
    ("archive", "Archive", SpecialUse::Archive),
];

pub struct EwsBackend {
    account: Account,
    endpoint: String,
}

impl EwsBackend {
    pub fn new(account: &Account) -> Result<Self, String> {
        let endpoint = endpoint_for(account);
        if !endpoint.starts_with("https://") || endpoint.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(anyos_std::i18n::t("Exchange Server requires an HTTPS endpoint.").into());
        }
        if account.is_oauth() && (account.oauth_provider != libentra::Provider::MicrosoftEws.id()
            || endpoint != ONLINE_ENDPOINT)
        {
            return Err(anyos_std::i18n::t("Use Exchange Online for Microsoft EWS sign-in.").into());
        }
        Ok(Self { account: account.clone(), endpoint })
    }

    /// Send a SOAP request body and parse the answer.
    fn call(&self, body: &str) -> Result<Document, String> {
        let envelope = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
             <soap:Envelope xmlns:soap=\"http://schemas.xmlsoap.org/soap/envelope/\" \
             xmlns:t=\"http://schemas.microsoft.com/exchange/services/2006/types\" \
             xmlns:m=\"http://schemas.microsoft.com/exchange/services/2006/messages\">\
             <soap:Header><t:RequestServerVersion Version=\"Exchange2013_SP1\"/></soap:Header>\
             <soap:Body>{}</soap:Body></soap:Envelope>",
            body
        );
        let headers = auth_header(&self.account)?;
        let resp = http(
            "POST",
            &self.endpoint,
            envelope.as_bytes(),
            "text/xml; charset=utf-8",
            &headers,
        )?;
        let text = String::from_utf8_lossy(&resp);
        let doc = Document::parse(&text).map_err(|_| String::from(anyos_std::i18n::t("Invalid answer from the Exchange server.")))?;
        if let Some(fault) = find_first(&doc.root, "faultstring") {
            return Err(anyos_std::i18n::tf("Exchange error: {}", &[&fault.text_content()]));
        }
        Ok(doc)
    }

    /// Like `call`, but fails when any response message reports an error.
    fn call_ok(&self, body: &str) -> Result<Document, String> {
        let doc = self.call(body)?;
        for msg in response_messages(&doc.root) {
            if let Some(err) = response_error(msg) {
                return Err(err);
            }
        }
        Ok(doc)
    }

    fn update_field(&self, id: &str, field: &str, value_xml: &str) -> Result<(), String> {
        let body = format!(
            "<m:UpdateItem MessageDisposition=\"SaveOnly\" ConflictResolution=\"AlwaysOverwrite\">\
             <m:ItemChanges><t:ItemChange><t:ItemId Id=\"{}\"/><t:Updates>\
             <t:SetItemField><t:FieldURI FieldURI=\"{}\"/><t:Message>{}</t:Message></t:SetItemField>\
             </t:Updates></t:ItemChange></m:ItemChanges></m:UpdateItem>",
            xml_escape(id),
            field,
            value_xml
        );
        self.call_ok(&body).map(|_| ())
    }

    fn create_message(&self, mime: &[u8], disposition: &str, folder: &str) -> Result<(), String> {
        let body = format!(
            "<m:CreateItem MessageDisposition=\"{}\">\
             <m:SavedItemFolderId><t:DistinguishedFolderId Id=\"{}\"/></m:SavedItemFolderId>\
             <m:Items><t:Message><t:MimeContent CharacterSet=\"UTF-8\">{}</t:MimeContent></t:Message></m:Items>\
             </m:CreateItem>",
            disposition,
            folder,
            base64::encode_str(mime)
        );
        self.call_ok(&body).map(|_| ())
    }

    /// Resolve the real ids of the root and the well-known folders.
    fn resolve_distinguished(&self, with_archive: bool) -> Result<Vec<(String, String)>, String> {
        let mut names: Vec<&str> = alloc::vec!["msgfolderroot"];
        for (wk, _, _) in WELL_KNOWN.iter() {
            if *wk != "archive" || with_archive {
                names.push(wk);
            }
        }
        let mut ids = String::new();
        for n in &names {
            ids.push_str(&format!("<t:DistinguishedFolderId Id=\"{}\"/>", n));
        }
        let body = format!(
            "<m:GetFolder><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape></m:FolderShape>\
             <m:FolderIds>{}</m:FolderIds></m:GetFolder>",
            ids
        );
        let doc = self.call(&body)?;
        let msgs = response_messages(&doc.root);
        let mut out = Vec::new();
        for (i, msg) in msgs.iter().enumerate() {
            if response_error(msg).is_some() {
                continue;
            }
            let Some(name) = names.get(i) else { break };
            if let Some(fid) = find_first(msg, "FolderId").and_then(|f| f.attr("Id")) {
                out.push((String::from(*name), String::from(fid)));
            }
        }
        Ok(out)
    }
}

impl Backend for EwsBackend {
    fn list_folders(&mut self) -> Result<Vec<RemoteFolder>, String> {
        let distinguished = match self.resolve_distinguished(true) {
            Ok(d) => d,
            // Servers older than Exchange 2013 do not know the archive folder.
            Err(_) => self.resolve_distinguished(false)?,
        };
        let root_id = distinguished
            .iter()
            .find(|(n, _)| n == "msgfolderroot")
            .map(|(_, id)| id.clone())
            .ok_or_else(|| String::from(anyos_std::i18n::t("The mailbox root folder could not be found.")))?;
        if !distinguished.iter().any(|(n, _)| n == "inbox") {
            return Err(String::from(anyos_std::i18n::t("The inbox could not be found.")));
        }

        let body = format!(
            "<m:FindFolder Traversal=\"Deep\"><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape>\
             <t:AdditionalProperties>\
             <t:FieldURI FieldURI=\"folder:DisplayName\"/>\
             <t:FieldURI FieldURI=\"folder:ParentFolderId\"/>\
             <t:FieldURI FieldURI=\"folder:FolderClass\"/>\
             <t:FieldURI FieldURI=\"folder:ChildFolderCount\"/>\
             </t:AdditionalProperties></m:FolderShape>\
             <m:ParentFolderIds><t:FolderId Id=\"{}\"/></m:ParentFolderIds></m:FindFolder>",
            xml_escape(&root_id)
        );
        let doc = self.call_ok(&body)?;

        struct Raw {
            id: String,
            parent: String,
            name: String,
            children: bool,
        }
        let mut raw: Vec<Raw> = Vec::new();
        let mut found = Vec::new();
        find_all(&doc.root, "Folder", &mut found);
        for f in found {
            let class = find_first(f, "FolderClass").map(|c| c.text_content()).unwrap_or_default();
            if !class.is_empty() && !class.starts_with("IPF.Note") {
                continue; // calendar, contacts, tasks, ...
            }
            let id = find_first(f, "FolderId").and_then(|e| e.attr("Id")).unwrap_or("");
            let parent = find_first(f, "ParentFolderId").and_then(|e| e.attr("Id")).unwrap_or("");
            let name = find_first(f, "DisplayName").map(|e| e.text_content()).unwrap_or_default();
            let children = find_first(f, "ChildFolderCount")
                .map(|e| e.text_content().trim().parse::<u32>().unwrap_or(0) > 0)
                .unwrap_or(false);
            if !id.is_empty() && !name.is_empty() {
                raw.push(Raw { id: String::from(id), parent: String::from(parent), name, children });
            }
        }

        let local_name_of = |id: &str| -> Option<(&'static str, SpecialUse)> {
            distinguished.iter().find(|(_, d)| d == id).and_then(|(n, _)| {
                WELL_KNOWN.iter().find(|(wk, _, _)| wk == n).map(|(_, local, su)| (*local, *su))
            })
        };

        let mut out: Vec<RemoteFolder> = Vec::new();
        for f in &raw {
            // Well-known folders get their IMAP-style name.
            if let Some((local, special)) = local_name_of(&f.id) {
                out.push(RemoteFolder {
                    name: String::from(local),
                    id: f.id.clone(),
                    special,
                    has_children: f.children,
                });
                continue;
            }
            // Other folders are named by their path below the root / a well-known folder.
            let mut segments: Vec<String> = alloc::vec![f.name.clone()];
            let mut parent = f.parent.clone();
            let mut guard = 0;
            while parent != root_id && guard < 16 {
                guard += 1;
                if let Some((local, _)) = local_name_of(&parent) {
                    segments.push(String::from(local));
                    break;
                }
                match raw.iter().find(|p| p.id == parent) {
                    Some(p) => {
                        segments.push(p.name.clone());
                        parent = p.parent.clone();
                    }
                    None => break,
                }
            }
            segments.reverse();
            out.push(RemoteFolder {
                name: segments.join("/"),
                id: f.id.clone(),
                special: SpecialUse::None,
                has_children: f.children,
            });
        }
        // A well-known folder that FindFolder did not list (e.g. the inbox is
        // always a child of the root, but be defensive).
        for (wk, local, special) in WELL_KNOWN.iter() {
            if out.iter().any(|f| f.name == *local) {
                continue;
            }
            if let Some((_, id)) = distinguished.iter().find(|(n, _)| n == wk) {
                out.push(RemoteFolder {
                    name: String::from(*local),
                    id: id.clone(),
                    special: *special,
                    has_children: false,
                });
            }
        }
        Ok(out)
    }

    fn list_messages(&mut self, folder_id: &str, limit: u32) -> Result<(Vec<RemoteMsg>, u32), String> {
        let mut out: Vec<RemoteMsg> = Vec::new();
        let mut total = 0u32;
        let mut offset = 0u32;
        loop {
            let want = (limit - out.len() as u32).min(PAGE).max(1);
            let body = format!(
                "<m:FindItem Traversal=\"Shallow\"><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape>\
                 <t:AdditionalProperties>\
                 <t:FieldURI FieldURI=\"message:IsRead\"/>\
                 <t:FieldURI FieldURI=\"item:Flag\"/>\
                 </t:AdditionalProperties></m:ItemShape>\
                 <m:IndexedPageItemView MaxEntriesReturned=\"{}\" Offset=\"{}\" BasePoint=\"Beginning\"/>\
                 <m:SortOrder><t:FieldOrder Order=\"Descending\">\
                 <t:FieldURI FieldURI=\"item:DateTimeReceived\"/></t:FieldOrder></m:SortOrder>\
                 <m:ParentFolderIds><t:FolderId Id=\"{}\"/></m:ParentFolderIds></m:FindItem>",
                want,
                offset,
                xml_escape(folder_id)
            );
            let doc = self.call_ok(&body)?;
            let mut got = 0u32;
            let mut last = true;
            if let Some(root) = find_first(&doc.root, "RootFolder") {
                total = root
                    .attr("TotalItemsInView")
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(total);
                last = root.attr("IncludesLastItemInRange") != Some("false");
            }
            if let Some(items) = find_first(&doc.root, "Items") {
                for item in items.child_elements() {
                    got += 1;
                    let Some(id) = find_first(item, "ItemId").and_then(|e| e.attr("Id")) else {
                        continue;
                    };
                    let seen = find_first(item, "IsRead")
                        .map(|e| e.text_content().trim() == "true")
                        .unwrap_or(false);
                    let flagged = find_first(item, "FlagStatus")
                        .map(|e| e.text_content().trim() == "Flagged")
                        .unwrap_or(false);
                    out.push(RemoteMsg { id: String::from(id), seen, flagged });
                }
            }
            offset += got;
            if got == 0 || last || out.len() as u32 >= limit {
                break;
            }
        }
        out.truncate(limit as usize);
        Ok((out, total))
    }

    fn fetch_mime(&mut self, id: &str) -> Result<Vec<u8>, String> {
        let body = format!(
            "<m:GetItem><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape>\
             <t:IncludeMimeContent>true</t:IncludeMimeContent></m:ItemShape>\
             <m:ItemIds><t:ItemId Id=\"{}\"/></m:ItemIds></m:GetItem>",
            xml_escape(id)
        );
        let doc = self.call_ok(&body)?;
        let mime = find_first(&doc.root, "MimeContent")
            .ok_or_else(|| String::from(anyos_std::i18n::t("The server returned no message content.")))?;
        Ok(base64::decode_str(&mime.text_content()))
    }

    fn set_seen(&mut self, id: &str, seen: bool) -> Result<(), String> {
        let v = if seen { "true" } else { "false" };
        self.update_field(id, "message:IsRead", &format!("<t:IsRead>{}</t:IsRead>", v))
    }

    fn set_flagged(&mut self, id: &str, flagged: bool) -> Result<(), String> {
        let v = if flagged { "Flagged" } else { "NotFlagged" };
        self.update_field(
            id,
            "item:Flag",
            &format!("<t:Flag><t:FlagStatus>{}</t:FlagStatus></t:Flag>", v),
        )
    }

    fn move_item(&mut self, id: &str, dest_folder_id: &str) -> Result<String, String> {
        let body = format!(
            "<m:MoveItem><m:ToFolderId><t:FolderId Id=\"{}\"/></m:ToFolderId>\
             <m:ItemIds><t:ItemId Id=\"{}\"/></m:ItemIds></m:MoveItem>",
            xml_escape(dest_folder_id),
            xml_escape(id)
        );
        let doc = self.call_ok(&body)?;
        Ok(find_first(&doc.root, "ItemId")
            .and_then(|e| e.attr("Id"))
            .map(String::from)
            .unwrap_or_default())
    }

    fn save_draft(&mut self, mime: &[u8]) -> Result<(), String> {
        self.create_message(mime, "SaveOnly", "drafts")
    }

    fn send(&mut self, mime: &[u8]) -> Result<(), String> {
        self.create_message(mime, "SendAndSaveCopy", "sentitems")
    }
}

// ── Endpoint ───────────────────────────────────────────────────────────────

/// EWS URL of an account: Exchange Online for OAuth accounts or an empty
/// host, otherwise `https://<host>[:port]/EWS/Exchange.asmx`.
fn endpoint_for(account: &Account) -> String {
    let host = account.incoming_host.trim();
    if host.starts_with("https://") || host.starts_with("http://") {
        if host.to_ascii_lowercase().ends_with(".asmx") {
            return String::from(host);
        }
        return format!("{}/EWS/Exchange.asmx", host.trim_end_matches('/'));
    }
    if host.is_empty() || (account.is_oauth() && host.eq_ignore_ascii_case("outlook.office365.com")) {
        return String::from(ONLINE_ENDPOINT);
    }
    match account.incoming_port {
        0 | 443 | 993 => format!("https://{}/EWS/Exchange.asmx", host),
        p => format!("https://{}:{}/EWS/Exchange.asmx", host, p),
    }
}

// ── XML helpers (namespace prefixes are ignored) ───────────────────────────

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// All descendants called `name` (without descending into matches).
fn find_all<'a>(el: &'a Element, name: &str, out: &mut Vec<&'a Element>) {
    for child in el.child_elements() {
        if local(child.name()) == name {
            out.push(child);
        } else {
            find_all(child, name, out);
        }
    }
}

fn find_first<'a>(el: &'a Element, name: &str) -> Option<&'a Element> {
    for child in el.child_elements() {
        if local(child.name()) == name {
            return Some(child);
        }
        if let Some(found) = find_first(child, name) {
            return Some(found);
        }
    }
    None
}

/// `...ResponseMessage` elements, in request order.
fn response_messages(root: &Element) -> Vec<&Element> {
    fn walk<'a>(el: &'a Element, out: &mut Vec<&'a Element>) {
        for child in el.child_elements() {
            if local(child.name()).ends_with("ResponseMessage") {
                out.push(child);
            } else {
                walk(child, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, &mut out);
    out
}

/// Error text of a response message, if it failed.
fn response_error(msg: &Element) -> Option<String> {
    if msg.attr("ResponseClass") != Some("Error") {
        return None;
    }
    let code = find_first(msg, "ResponseCode").map(|e| e.text_content()).unwrap_or_default();
    let text = find_first(msg, "MessageText").map(|e| e.text_content()).unwrap_or_default();
    Some(match (code.is_empty(), text.is_empty()) {
        (false, false) => format!("{}: {}", code, text),
        (false, true) => code,
        (true, false) => text,
        _ => String::from(anyos_std::i18n::t("The Exchange server reported an error.")),
    })
}
