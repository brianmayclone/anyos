//! Which tables of a package belong to Windows Installer itself.

/// Tables with a meaning for the installer (Windows Installer SDK, "Database
/// Tables"). It ignores every other one, only custom actions read them.
const STANDARD: &[&str] = &[
    "ActionText", "AdminExecuteSequence", "AdminUISequence", "AdvtExecuteSequence", "AppId", "AppSearch",
    "BBControl", "Billboard", "Binary", "BindImage", "CCPSearch", "CheckBox", "Class", "ComboBox",
    "CompLocator", "Complus", "Component", "Condition", "Control", "ControlCondition", "ControlEvent",
    "CreateFolder", "CustomAction", "Dialog", "Directory", "DrLocator", "DuplicateFile", "Environment",
    "Error", "EventMapping", "Extension", "Feature", "FeatureComponents", "File", "FileSFPCatalog", "Font",
    "Icon", "IniFile", "IniLocator", "InstallExecuteSequence", "InstallUISequence", "IsolatedComponent",
    "LaunchCondition", "ListBox", "ListView", "LockPermissions", "Media", "MIME", "MoveFile",
    "ODBCAttribute", "ODBCDataSource", "ODBCDriver", "ODBCSourceAttribute", "ODBCTranslator", "Patch",
    "PatchPackage", "ProgId", "Property", "PublishComponent", "RadioButton", "Registry", "RegLocator",
    "RemoveFile", "RemoveIniFile", "RemoveRegistry", "ReserveCost", "SelfReg", "ServiceControl",
    "ServiceInstall", "SFPCatalog", "Shortcut", "Signature", "TextStyle", "TypeLib", "UIText", "Upgrade",
    "Verb",
];

/// Whether only the actions of the package know this table. InstallShield's
/// tables have rules of their own, new tables of the installer start with "Msi".
pub(super) fn custom(key: &str) -> bool {
    key.strip_prefix('!').is_some_and(|name| {
        !STANDARD.contains(&name)
            && !["Msi", "Module", "IS"].iter().any(|prefix| name.starts_with(prefix))
            && !matches!(name, "_Columns" | "_Storages" | "_Streams" | "_Tables" | "_TransformView" | "_Validation")
    })
}

#[test]
fn custom_tables() {
    assert!(custom("!Wix4XmlConfig") && custom("!_sqlAction"));
    assert!(!custom("!IniFile") && !custom("!MsiEmbeddedChainer") && !custom("!ISRegistry") && !custom("Data"));
}
