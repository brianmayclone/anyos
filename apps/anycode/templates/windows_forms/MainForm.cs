using System;
using System.Windows.Forms;

namespace @NAMESPACE@;

public partial class MainForm : Form
{
    public MainForm()
    {
        InitializeComponent();
    }

    private void greetButton_Click(object sender, EventArgs e)
    {
        greeting.Text = $"Hello, {nameBox.Text}!";
    }
}
