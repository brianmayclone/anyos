from flask import Flask, render_template, request

app = Flask(__name__)


@app.get("/")
def home():
    return render_template("home.html")


@app.get("/api/greeting")
def greeting():
    name = request.args.get("name", "").strip() or "World"
    return {"text": f"Hello, {name}!"}


if __name__ == "__main__":
    app.run(host="127.0.0.1", port=5000)
