namespace Demo
{
    partial class Form1
    {
        /// <summary>
        /// Required designer variable.
        /// </summary>
        private System.ComponentModel.IContainer components = null;

        /// <param name="disposing">true if managed resources should be disposed; otherwise, false.</param>
        protected override void Dispose(bool disposing)
        {
            if (disposing && (components != null))
            {
                components.Dispose();
            }
            base.Dispose(disposing);
        }

        #region Windows Form Designer generated code

        /// <summary>
        /// Required method for Designer support - do not modify
        /// the contents of this method with the code editor.
        /// </summary>
        private void InitializeComponent()
        {
            this.components = new System.ComponentModel.Container();
            this.button1 = new System.Windows.Forms.Button();
            this.textBox1 = new System.Windows.Forms.TextBox();
            this.notes = new System.Windows.Forms.TextBox();
            this.choice = new System.Windows.Forms.ComboBox();
            this.names = new System.Windows.Forms.ListBox();
            this.amount = new System.Windows.Forms.NumericUpDown();
            this.gauge1 = new Demo.Controls.Gauge();
            this.groupBox1 = new System.Windows.Forms.GroupBox();
            this.inside = new System.Windows.Forms.RadioButton();
            this.timer1 = new System.Windows.Forms.Timer(this.components);
            ((System.ComponentModel.ISupportInitialize)(this.amount)).BeginInit();
            this.groupBox1.SuspendLayout();
            this.SuspendLayout();
            // 
            // button1
            // 
            this.button1.Anchor = ((System.Windows.Forms.AnchorStyles)((System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Right)));
            this.button1.Font = new System.Drawing.Font("Segoe UI", 9F, System.Drawing.FontStyle.Bold);
            this.button1.ForeColor = System.Drawing.Color.Red;
            this.button1.Location = new System.Drawing.Point(397, 326);
            this.button1.Name = "button1";
            this.button1.Size = new System.Drawing.Size(75, 23);
            this.button1.TabIndex = 0;
            this.button1.Text = "&Save";
            this.button1.UseVisualStyleBackColor = true;
            this.button1.Click += new System.EventHandler(this.button1_Click);
            // 
            // textBox1
            // 
            this.textBox1.Location = new System.Drawing.Point(12, 12);
            this.textBox1.Name = "textBox1";
            this.textBox1.Size = new System.Drawing.Size(200, 20);
            this.textBox1.TabIndex = 1;
            // 
            // notes
            // 
            this.notes.Location = new System.Drawing.Point(12, 40);
            this.notes.Multiline = true;
            this.notes.Name = "notes";
            this.notes.Size = new System.Drawing.Size(200, 80);
            this.notes.TabIndex = 2;
            this.notes.Text = "One line\r\nand " +
    "another";
            // 
            // choice
            // 
            this.choice.DropDownStyle = System.Windows.Forms.ComboBoxStyle.DropDownList;
            this.choice.FormattingEnabled = true;
            this.choice.Items.AddRange(new object[] {
            "One",
            "Two, or three"});
            this.choice.Location = new System.Drawing.Point(12, 130);
            this.choice.Name = "choice";
            this.choice.Size = new System.Drawing.Size(121, 21);
            this.choice.TabIndex = 3;
            // 
            // names
            // 
            this.names.Location = new System.Drawing.Point(12, 160);
            this.names.Name = "names";
            this.names.Size = new System.Drawing.Size(120, 95);
            this.names.TabIndex = 4;
            // 
            // amount
            // 
            this.amount.Location = new System.Drawing.Point(12, 270);
            this.amount.Name = "amount";
            this.amount.Size = new System.Drawing.Size(120, 20);
            this.amount.TabIndex = 5;
            this.amount.Value = new decimal(new int[] {
            5,
            0,
            0,
            -2147483648});
            // 
            // gauge1
            // 
            this.gauge1.Location = new System.Drawing.Point(240, 12);
            this.gauge1.Name = "gauge1";
            this.gauge1.Scale = Demo.Controls.Gauge.Default;
            this.gauge1.Size = new System.Drawing.Size(100, 100);
            this.gauge1.TabIndex = 6;
            // 
            // groupBox1
            // 
            this.groupBox1.Controls.Add(this.inside);
            this.groupBox1.Location = new System.Drawing.Point(240, 130);
            this.groupBox1.Name = "groupBox1";
            this.groupBox1.Size = new System.Drawing.Size(200, 100);
            this.groupBox1.TabIndex = 7;
            this.groupBox1.TabStop = false;
            this.groupBox1.Text = "groupBox1";
            // 
            // inside
            // 
            this.inside.AutoSize = true;
            this.inside.Location = new System.Drawing.Point(7, 20);
            this.inside.Name = "inside";
            this.inside.Size = new System.Drawing.Size(85, 17);
            this.inside.TabIndex = 9;
            // 
            // timer1
            // 
            this.timer1.Interval = 500;
            // 
            // Form1
            // 
            this.AcceptButton = this.button1;
            this.AutoScaleDimensions = new System.Drawing.SizeF(6F, 13F);
            this.AutoScaleMode = System.Windows.Forms.AutoScaleMode.Font;
            this.BackColor = System.Drawing.Color.FromArgb(((int)(((byte)(255)))), ((int)(((byte)(255)))), ((int)(((byte)(192)))));
            this.ClientSize = new System.Drawing.Size(484, 361);
            this.Controls.Add(this.button1);
            this.Controls.Add(this.textBox1);
            this.Controls.Add(this.notes);
            this.Controls.Add(this.choice);
            this.Controls.Add(this.names);
            this.Controls.Add(this.amount);
            this.Controls.Add(this.gauge1);
            this.Controls.Add(this.groupBox1);
            this.Name = "Form1";
            this.Text = "My \"First\" Form";
            this.Load += new System.EventHandler(this.Form1_Load);
            ((System.ComponentModel.ISupportInitialize)(this.amount)).EndInit();
            this.groupBox1.ResumeLayout(false);
            this.groupBox1.PerformLayout();
            this.ResumeLayout(false);
            this.PerformLayout();

        }

        #endregion

        private System.Windows.Forms.Button button1;
        private System.Windows.Forms.TextBox textBox1;
        private System.Windows.Forms.TextBox notes;
        private System.Windows.Forms.ComboBox choice;
        private System.Windows.Forms.ListBox names;
        private System.Windows.Forms.NumericUpDown amount;
        private Demo.Controls.Gauge gauge1;
        private System.Windows.Forms.GroupBox groupBox1;
        private System.Windows.Forms.RadioButton inside;
        private System.Windows.Forms.Timer timer1;
    }
}
