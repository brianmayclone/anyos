"""python3 -m unittest tests/anycode_templates.py

Runs the notebooks and programs of the Python templates of anyOS Studio.
Needs IPython, pandas, Matplotlib and scikit-learn."""
import contextlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(__file__))
from anycode_notebook import Kernel, shown, text

TEMPLATES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../apps/anycode/templates/python")

@contextlib.contextmanager
def project(name):
    with tempfile.TemporaryDirectory() as folder:
        root = shutil.copytree(os.path.join(TEMPLATES, name), os.path.join(folder, "project"))
        yield root

class Templates(unittest.TestCase):
    def cells(self, root, name):
        with open(os.path.join(root, name)) as file:
            book = json.load(file)
        kernel = Kernel()
        try:
            kernel.send(folder=root)
            seen = []
            for cell in book["cells"]:
                if cell["cell_type"] == "code":
                    messages = kernel.run("".join(cell["source"]))
                    self.assertTrue(messages[-1]["good"], messages)
                    self.assertEqual(text(messages, "stderr"), "")
                    seen.append(messages)
            return seen
        finally:
            kernel.close()

    def test_data(self):
        with project("data") as root:
            head, sums, chart = self.cells(root, "analysis.ipynb")
        self.assertIn("2025-01-01", shown(head, "execute_result")[0]["data"]["text/plain"])
        self.assertIn("Cocoa", shown(sums, "execute_result")[0]["data"]["text/plain"])
        self.assertIn("image/png", shown(chart, "display_data")[0]["data"])

    def test_learning(self):
        with project("learning") as root:
            run = lambda: subprocess.run([sys.executable, "main.py"], cwd=root, capture_output=True, text=True)
            early = run()
            self.assertEqual((early.returncode, early.stderr.count("training.ipynb")), (1, 1), early.stderr)
            seen = self.cells(root, "training.ipynb")
            self.assertGreater(float(text(seen[2]).split("%")[0]), 95)
            late = run()
        self.assertEqual((late.returncode, late.stdout.count("The model reads")), (0, 3), late.stderr)

if __name__ == "__main__":
    unittest.main()
