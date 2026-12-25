from app import app


def test_greeting():
    answer = app.test_client().get("/api/greeting?name=Ada")
    assert answer.get_json() == {"text": "Hello, Ada!"}


def test_home():
    assert app.test_client().get("/").status_code == 200
