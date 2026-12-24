using System.Drawing;
using System.Windows.Forms;

namespace @NAMESPACE@;

partial class MainForm
{
    /// <summary>
    /// Holds what the form releases when it is closed.
    /// </summary>
    private System.ComponentModel.IContainer components = null;

    protected override void Dispose(bool disposing)
    {
        if (disposing)
        {
            components?.Dispose();
        }
        base.Dispose(disposing);
    }

    /// <summary>
    /// Written by the designer. Code of your own belongs in MainForm.cs.
    /// </summary>
    private void InitializeComponent()
    {
        greeting = new Label();
        nameBox = new TextBox();
        greetButton = new Button();
        SuspendLayout();
        // 
        // greeting
        // 
        greeting.Location = new Point(24, 24);
        greeting.Name = "greeting";
        greeting.Size = new Size(312, 24);
        greeting.TabIndex = 0;
        greeting.Text = "What is your name?";
        // 
        // nameBox
        // 
        nameBox.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
        nameBox.Location = new Point(24, 56);
        nameBox.Name = "nameBox";
        nameBox.Size = new Size(312, 27);
        nameBox.TabIndex = 1;
        // 
        // greetButton
        // 
        greetButton.Anchor = AnchorStyles.Top | AnchorStyles.Right;
        greetButton.Location = new Point(240, 96);
        greetButton.Name = "greetButton";
        greetButton.Size = new Size(96, 30);
        greetButton.TabIndex = 2;
        greetButton.Text = "Greet";
        greetButton.UseVisualStyleBackColor = true;
        greetButton.Click += greetButton_Click;
        // 
        // MainForm
        // 
        AcceptButton = greetButton;
        AutoScaleDimensions = new SizeF(8F, 20F);
        AutoScaleMode = AutoScaleMode.Font;
        ClientSize = new Size(360, 240);
        Controls.Add(greetButton);
        Controls.Add(nameBox);
        Controls.Add(greeting);
        Name = "MainForm";
        Text = "@TITLE@";
        ResumeLayout(false);
        PerformLayout();
    }

    private Label greeting;
    private TextBox nameBox;
    private Button greetButton;
}
