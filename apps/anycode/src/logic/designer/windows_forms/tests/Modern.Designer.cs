namespace Demo;

partial class MainForm
{
    private System.ComponentModel.IContainer? components = null;

    protected override void Dispose(bool disposing)
    {
        if (disposing)
            components?.Dispose();
        base.Dispose(disposing);
    }

    /* InitializeComponent() { } */
    private void InitializeComponent()
    {
        save = new Button();
        groupBox1 = new GroupBox();
        table = new TableLayoutPanel();
        cell = new();
        SuspendLayout();
        //
        // save
        //
        save.Location = new Point(12, 12); // Top left.
        save.Name = "save";
        save.Size = new Size(94, 29);
        save.TabIndex = 0;
        save.Text = @"The ""old"" text";
        //
        // groupBox1
        //
        groupBox1.Location = new Point(12, 60);
        groupBox1.Name = "groupBox1";
        groupBox1.Size = new Size(250, 125);
        groupBox1.TabIndex = 1;
        groupBox1.Text = "Options";
        //
        // table
        //
        table.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50F));
        table.Controls.Add(cell, 1, 0);
        table.Location = new Point(300, 60);
        table.Name = "table";
        table.Size = new Size(200, 100);
        table.TabIndex = 2;
        //
        // MainForm
        //
        AutoScaleDimensions = new SizeF(8F, 20F);
        AutoScaleMode = AutoScaleMode.Font;
        ClientSize = new Size(800, 450);
        Controls.AddRange([save, groupBox1, table]);
        Name = "MainForm";
        Text = "Form";
        ResumeLayout(false);
    }

    private Button save;
    private GroupBox groupBox1;
    private TableLayoutPanel table;
    private Label cell;
}
