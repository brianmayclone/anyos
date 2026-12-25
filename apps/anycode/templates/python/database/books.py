import sqlite3
from pathlib import Path

SCHEMA = Path(__file__).with_name("schema.sql")


def connect(file):
    database = sqlite3.connect(file)
    database.execute("PRAGMA foreign_keys = ON")
    database.executescript(SCHEMA.read_text())
    return database


def add(database, title, author, year):
    # Values go in place of the question marks, never into the text itself.
    with database:
        database.execute("INSERT OR IGNORE INTO author (name) VALUES (?)", (author,))
        database.execute(
            "INSERT INTO book (title, year, author_id) SELECT ?, ?, id FROM author WHERE name = ?",
            (title, year, author),
        )


def older_than(database, year):
    return database.execute(
        "SELECT book.title, author.name, book.year FROM book"
        " JOIN author ON author.id = book.author_id"
        " WHERE book.year < ? ORDER BY book.year",
        (year,),
    ).fetchall()


def count(database):
    return database.execute("SELECT count(*) FROM book").fetchone()[0]
