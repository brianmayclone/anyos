"""Reads digits with the model that training.ipynb has saved."""
import sys
from pathlib import Path

import joblib
from sklearn.datasets import load_digits

MODEL = Path(__file__).with_name("model.joblib")


def draw(picture):
    return "\n".join("".join(" .:+#"[min(int(dot) // 4, 4)] * 2 for dot in row) for row in picture)


def main():
    if not MODEL.exists():
        sys.exit("There is no model yet. Run all cells of training.ipynb first.")
    model = joblib.load(MODEL)
    digits = load_digits()
    for number in (5, 42, 1000):
        print(draw(digits.images[number]))
        print(f"The model reads {model.predict(digits.data[[number]])[0]}, it is {digits.target[number]}.\n")


if __name__ == "__main__":
    main()
