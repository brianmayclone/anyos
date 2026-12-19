// SPDX-License-Identifier: MIT
use alloc::string::String;

#[derive(Clone, Copy, PartialEq)]
pub enum Provider {
    Google,
    /// Microsoft 365 / Outlook.com over IMAP + SMTP.
    Microsoft,
    /// Microsoft 365 over the Graph REST API.
    MicrosoftGraph,
    MicrosoftCalendar,
    MicrosoftContacts,
    /// Interactive consent for the selected services. Never hand this token to an app.
    MicrosoftServices {
        mail: bool,
        calendar: bool,
        contacts: bool,
    },
    /// Exchange Online over EWS.
    MicrosoftEws,
}

impl Provider {
    pub fn id(self) -> &'static str {
        match self {
            Provider::Google => "google",
            Provider::Microsoft => "microsoft",
            Provider::MicrosoftGraph => "microsoft-graph",
            Provider::MicrosoftCalendar => "microsoft-calendar",
            Provider::MicrosoftContacts => "microsoft-contacts",
            Provider::MicrosoftServices { .. } => "microsoft-services",
            Provider::MicrosoftEws => "microsoft-ews",
        }
    }

    /// Any of the Microsoft identity platform variants.
    pub(super) fn is_microsoft(self) -> bool {
        !matches!(self, Provider::Google)
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "google" => Some(Provider::Google),
            "microsoft" => Some(Provider::Microsoft),
            "microsoft-graph" => Some(Provider::MicrosoftGraph),
            "microsoft-calendar" => Some(Provider::MicrosoftCalendar),
            "microsoft-contacts" => Some(Provider::MicrosoftContacts),
            "microsoft-ews" => Some(Provider::MicrosoftEws),
            _ => None,
        }
    }

    pub(super) fn scope(self) -> String {
        match self {
            Provider::MicrosoftServices {
                mail,
                calendar,
                contacts,
            } => {
                let mut selected = String::new();
                for (enabled, provider) in [
                    (mail, Self::MicrosoftGraph),
                    (calendar, Self::MicrosoftCalendar),
                    (contacts, Self::MicrosoftContacts),
                ] {
                    if enabled {
                        let scope = provider.scope();
                        selected.push_str(scope.trim_end_matches("offline_access"));
                    }
                }
                if !selected.is_empty() {
                    selected.push_str("offline_access");
                }
                return selected;
            }
            Provider::MicrosoftContacts => {
                "https://graph.microsoft.com/Contacts.Read offline_access"
            }
            Provider::Google => "https://mail.google.com/",
            Provider::Microsoft => {
                "https://outlook.office.com/IMAP.AccessAsUser.All \
                 https://outlook.office.com/SMTP.Send offline_access"
            }
            Provider::MicrosoftCalendar => {
                "https://graph.microsoft.com/Calendars.Read offline_access"
            }
            Provider::MicrosoftGraph => {
                "https://graph.microsoft.com/Mail.ReadWrite \
                 https://graph.microsoft.com/Mail.Send offline_access"
            }
            Provider::MicrosoftEws => {
                "https://outlook.office365.com/EWS.AccessAsUser.All offline_access"
            }
        }
        .into()
    }

    /// Host used in the loopback redirect URI (must match the registration).
    pub(super) fn redirect_host(self) -> &'static str {
        match self {
            Provider::Google => "127.0.0.1",
            _ => "localhost",
        }
    }
}

impl Provider {
    pub(super) fn combined(self) -> bool {
        matches!(self, Self::MicrosoftServices { .. })
    }

    /// Check the provider's actual token response, including unexpected privileges.
    pub(super) fn permits(self, actual: &str) -> bool {
        let expected = self.scope();
        fn scopes(s: &str) -> &str {
            s.strip_prefix("https://graph.microsoft.com/").unwrap_or(s)
        }
        let normalize = |s: &str| scopes(s).to_ascii_lowercase();
        let bookkeeping = |s: &str| matches!(s, "openid" | "profile" | "email" | "offline_access");
        expected.split_ascii_whitespace().all(|e| {
            bookkeeping(e)
                || actual
                    .split_ascii_whitespace()
                    .any(|a| normalize(a) == normalize(e))
        }) && actual.split_ascii_whitespace().all(|a| {
            bookkeeping(a)
                || expected
                    .split_ascii_whitespace()
                    .any(|e| normalize(a) == normalize(e))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_selected_services() {
        for mask in 0..8 {
            let p = Provider::MicrosoftServices {
                mail: mask & 1 > 0,
                calendar: mask & 2 > 0,
                contacts: mask & 4 > 0,
            };
            let scope = p.scope();
            assert_eq!(
                scope.matches("offline_access").count(),
                usize::from(mask != 0)
            );
            for (i, key) in ["Mail.ReadWrite", "Calendars.Read", "Contacts.Read"]
                .into_iter()
                .enumerate()
            {
                assert_eq!(scope.contains(key), mask & (1 << i) > 0);
            }
            assert_eq!(scope.contains("Mail.Send"), mask & 1 > 0);
        }
    }

    #[test]
    fn reject_excess_or_missing_scope() {
        assert!(Provider::MicrosoftCalendar.permits("Calendars.Read openid"));
        assert!(Provider::MicrosoftContacts.permits("https://graph.microsoft.com/Contacts.Read"));
        assert!(Provider::MicrosoftGraph.permits("Mail.Send Mail.ReadWrite"));
        assert!(!Provider::MicrosoftGraph.permits("Mail.Send"));
        assert!(!Provider::MicrosoftCalendar.permits("Calendars.Read Mail.Send"));
        assert!(!Provider::MicrosoftContacts.permits("https://invalid.invalid/Contacts.Read"));
        assert!(!Provider::MicrosoftContacts.permits(""));
    }
}
