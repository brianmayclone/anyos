use super::*;

/// As made by versions of the .NET Framework.
const CLASSIC: &str = include_str!("tests/Classic.Designer.cs");
/// As made for newer versions, here with what other tools wrote into it.
const MODERN: &str = include_str!("tests/Modern.Designer.cs");

fn changed(source: &str, change: impl Fn(&mut DesignerDocument)) -> String {
    let mut doc = read(source).unwrap();
    change(&mut doc);
    let text = write(&doc).unwrap();
    // What is written reads as the form that was wanted.
    assert_eq!(write(&read(&text).unwrap()).unwrap(), text);
    text
}

/// Lines that are only in one of the texts: gone and new ones.
fn difference(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
    let lines = |text: &str| text.lines().map(|l| String::from(l.trim())).filter(|l| !l.is_empty() && l != "//").collect::<Vec<_>>();
    let (old, new) = (lines(old), lines(new));
    let mut rest = new.clone();
    let gone = old.into_iter().filter(|line| match rest.iter().position(|l| l == line) {
        Some(at) => {
            rest.remove(at);
            false
        }
        None => true,
    });
    (gone.collect(), rest)
}

fn control<'a>(doc: &'a DesignerDocument, name: &str) -> &'a DesignerControl {
    doc.control(name).unwrap_or_else(|| panic!("{name}"))
}

#[test]
fn a_form_is_read() {
    let doc = read(CLASSIC).unwrap();
    assert_eq!((doc.form_name.as_str(), doc.title.as_str()), ("Form1", "My \"First\" Form"));
    assert_eq!((doc.width, doc.height), (484, 361));
    assert_eq!(doc.on_load, "Form1_Load");
    assert_eq!(doc.background, "#FFFFFFC0");
    let button = control(&doc, "button1");
    assert_eq!((button.x, button.y, button.width, button.height), (397, 326, 75, 23));
    assert_eq!((button.text.as_str(), button.property_value("Anchor").as_str()), ("&Save", "Right, Bottom"));
    assert_eq!(button.set_value("OnClick"), "button1_Click");
    assert_eq!(button.set_value("TextColor"), "#FFFF0000");
    let kinds = ["textBox1", "notes", "choice", "names", "amount", "gauge1", "groupBox1", "inside"].map(|n| control(&doc, n).kind.as_str());
    assert_eq!(kinds, ["TextField", "TextArea", "DropDown", "ListBox", "Stepper", "Panel", "GroupBox", "RadioButton"]);
    assert_eq!(control(&doc, "choice").property_value("Items"), "One|Two, or three");
    assert_eq!(control(&doc, "amount").property_value("Value"), "-5");
    assert_eq!(control(&doc, "gauge1").property_value("Class"), "Gauge");
    assert_eq!(control(&doc, "inside").parent_name(), Some("groupBox1"));
    // The one added first lies in front.
    assert_eq!(doc.controls.last().unwrap().name, "button1");
    // No control on the form.
    assert!(doc.control("timer1").is_none());
}

#[test]
fn nothing_changes_without_a_change() {
    for source in [CLASSIC, MODERN] {
        assert_eq!(write(&read(source).unwrap()).unwrap(), source);
    }
    assert!(read("class Resources { static string A => \"\"; }").is_none());
    assert!(read(&CLASSIC.replace("this.timer1.Interval = 500;", "resources.ApplyResources(this.timer1, \"timer1\");")).is_none());
    for cut in (0..CLASSIC.len()).step_by(37) {
        let _ = read(&CLASSIC[..cut]);
    }
}

#[test]
fn only_the_changed_statement_is_touched() {
    let text = changed(CLASSIC, |doc| doc.set_control_bounds("button1", 10, 20, 80, 30).unwrap());
    let (gone, new) = difference(CLASSIC, &text);
    assert_eq!(gone, ["this.button1.Location = new System.Drawing.Point(397, 326);", "this.button1.Size = new System.Drawing.Size(75, 23);"]);
    assert_eq!(new, ["this.button1.Location = new System.Drawing.Point(10, 20);", "this.button1.Size = new System.Drawing.Size(80, 30);"]);

    let text = changed(MODERN, |doc| doc.update_control_property("save", "Text", "Say \"hi\"\\").unwrap());
    assert_eq!(difference(MODERN, &text).1, [r#"save.Text = "Say \"hi\"\\";"#]);
}

#[test]
fn values_are_written_and_taken_back() {
    let text = changed(CLASSIC, |doc| {
        doc.update_control_property("button1", "Enabled", "false").unwrap();
        doc.update_control_property("button1", "Anchor", "Left, Top").unwrap();
        doc.update_control_property("amount", "Value", "12").unwrap();
        doc.update_control_property("choice", "Items", "A|B").unwrap();
        doc.update_control_property("names", "BackgroundColor", "#FF010203").unwrap();
        doc.title = "Other".into();
    });
    let (gone, new) = difference(CLASSIC, &text);
    // Two of the four statements have several lines.
    assert_eq!(gone.len(), 10, "{gone:?}");
    for line in [
        "this.button1.Enabled = false;",
        "this.amount.Value = new decimal(new int[] { 12, 0, 0, 0 });",
        "this.choice.Items.AddRange(new object[] { \"A\", \"B\" });",
        "this.names.BackColor = System.Drawing.Color.FromArgb(1, 2, 3);",
        "this.Text = \"Other\";",
    ] {
        assert!(new.iter().any(|l| l == line), "{line} {new:?}");
    }
}

#[test]
fn new_controls_get_all_they_need() {
    for (source, lines) in [
        (CLASSIC, ["this.checkBox1 = new System.Windows.Forms.CheckBox();", "this.groupBox1.Controls.Add(this.checkBox1);",
            "this.checkBox1.Location = new System.Drawing.Point(8, 40);", "this.checkBox1.TabIndex = 10;", "private System.Windows.Forms.CheckBox checkBox1;"]),
        (MODERN, ["checkBox1 = new CheckBox();", "groupBox1.Controls.Add(checkBox1);",
            "checkBox1.Location = new Point(8, 40);", "checkBox1.TabIndex = 3;", "private CheckBox checkBox1;"]),
    ] {
        let text = changed(source, |doc| {
            assert_eq!(doc.add_control("CheckBox", 8, 40, Some("groupBox1"), None).unwrap(), "checkBox1");
        });
        let (gone, new) = difference(source, &text);
        assert!(gone.is_empty(), "{gone:?}");
        for line in lines {
            assert!(new.iter().any(|l| l == line), "{line} {new:#?}");
        }
        assert_eq!(text.contains("\r\n"), source.contains("\r\n"));
        assert_eq!(text.matches('\n').count(), text.matches("\r\n").count().max(if source.contains('\r') { 0 } else { text.matches('\n').count() }));
        // Made before it is used, and before the form is ready.
        let at = |what: &str| text.find(what).unwrap();
        assert!(at("checkBox1 = new") < at("checkBox1.Location") && at("checkBox1.Location") < at("ClientSize"));
    }
}

#[test]
fn an_empty_form_takes_every_control() {
    const EMPTY: &str = "partial class Form1\n{\n    private void InitializeComponent()\n    {\n        this.SuspendLayout();\n        this.ClientSize = new System.Drawing.Size(400, 300);\n        this.ResumeLayout(false);\n    }\n}\n";
    for (kind, ..) in TOOLBOX {
        let text = changed(EMPTY, |doc| {
            let name = doc.add_control(kind, 10, 20, None, None).unwrap();
            let other = doc.add_control(kind, 40, 20, None, None).unwrap();
            assert_ne!(name, other);
        });
        let doc = read(&text).unwrap();
        assert_eq!(doc.controls.len(), 2);
        assert_eq!(doc.controls[0].kind.as_str(), *kind);
    }
}

#[test]
fn removed_controls_leave_nothing_behind() {
    let text = changed(CLASSIC, |doc| doc.remove_controls(&["button1".into(), "groupBox1".into()]));
    assert!(!text.contains("button1") && !text.contains("inside") && !text.contains("groupBox1"), "{text}");
    assert!(text.contains("this.timer1.Interval = 500;"));
    let (_, new) = difference(CLASSIC, &text);
    assert!(new.is_empty(), "{new:?}");
}

#[test]
fn a_new_name_is_used_everywhere() {
    let text = changed(CLASSIC, |doc| doc.update_control_property("button1", "Name", "saveButton").unwrap());
    assert!(text.contains("this.saveButton.Name = \"saveButton\";") && text.contains("// saveButton"));
    assert!(text.contains("this.AcceptButton = this.saveButton;"));
    // The function keeps its name, it is in the other file.
    assert!(text.contains("this.saveButton.Click += new System.EventHandler(this.button1_Click);"));
    let mut doc = read(CLASSIC).unwrap();
    assert!(doc.update_control_property("button1", "Name", "timer1").is_err());
}

#[test]
fn order_and_container_change() {
    let text = changed(CLASSIC, |doc| doc.reorder(&["button1".into()], false));
    let (gone, new) = difference(CLASSIC, &text);
    assert!(gone.is_empty() && new.is_empty(), "{gone:?} {new:?}");
    assert_eq!(read(&text).unwrap().controls[0].name, "button1");
    let text = changed(CLASSIC, |doc| doc.move_into("textBox1", Some("groupBox1"), None, (5, 30)));
    assert!(text.contains("this.groupBox1.Controls.Add(this.textBox1);") && !text.contains("this.Controls.Add(this.textBox1);"));
}

#[test]
fn values_from_code_stay() {
    let mut doc = read(CLASSIC).unwrap();
    doc.update_control_property("names", "Enabled", "false").unwrap();
    let source = CLASSIC.replace("this.names.Name = \"names\";", "this.names.Name = \"names\";\r\n            this.names.Enabled = Settings.Ready;");
    let mut doc = read(&source).unwrap();
    doc.update_control_property("names", "Enabled", "false").unwrap();
    assert!(write(&doc).is_err());
}

#[test]
fn functions_are_added_once() {
    const CODE: &str = "using System;\r\nusing System.Windows.Forms;\r\n\r\nnamespace Demo\r\n{\r\n    public partial class Form1 : Form\r\n    {\r\n        public Form1()\r\n        {\r\n            InitializeComponent();\r\n        }\r\n    }\r\n}\r\n";
    let new = ensure_handler(CODE, "Form1", "link_Click", "LinkLabelLinkClicked").unwrap().unwrap();
    assert!(new.contains("        }\r\n\r\n        private void link_Click(object sender, LinkLabelLinkClickedEventArgs e)\r\n        {\r\n            \r\n        }\r\n    }\r\n}"), "{new}");
    assert!(ensure_handler(&new, "Form1", "link_Click", "").unwrap().is_none());
    assert!(ensure_handler(CODE, "Form2", "a", "").is_err());
    let small = ensure_handler("namespace D;\npartial class Form1 : Form { }\n", "Form1", "a", "").unwrap().unwrap();
    assert!(small.contains("{ \n    private void a(object sender, System.EventArgs e)\n"), "{small}");
    let code = "class Form1 { void A() { button1.Text = this.button1.Name + other.button1 + \"button1\"; } }";
    assert_eq!(rename_in_code(code, "Form1", "button1", "ok").unwrap(), "class Form1 { void A() { ok.Text = this.ok.Name + other.button1 + \"button1\"; } }");
}

#[test]
fn events_are_connected() {
    let text = changed(MODERN, |doc| {
        doc.update_control_property("save", "OnClick", "save_Click").unwrap();
        doc.on_load = "Main_Load".into();
    });
    let (gone, new) = difference(MODERN, &text);
    assert!(gone.is_empty());
    assert_eq!(new, ["save.Click += save_Click;", "Load += Main_Load;"]);
    let doc = read(MODERN).unwrap();
    assert_eq!(doc.handler_for(doc.control("save"), "OnClick"), "save_Click");
    assert_eq!(doc.handler_for(None, "OnLoad"), "MainForm_Load");
}

#[test]
fn texts_appear_without_the_mark_for_the_keyboard() {
    let mut doc = read(CLASSIC).unwrap();
    assert_eq!(shown_text(&doc, doc.control("button1").unwrap()).as_deref(), Some("Save"));
    doc.controls.iter_mut().find(|c| c.name == "button1").unwrap().text = "A && &B&".into();
    assert_eq!(shown_text(&doc, doc.control("button1").unwrap()).as_deref(), Some("A & B"));
}
