import books


def test_older_books():
    database = books.connect(":memory:")
    books.add(database, "New", "Ada", 2020)
    books.add(database, "Old", "Ada", 1900)
    assert books.older_than(database, 2000) == [("Old", "Ada", 1900)]
    assert books.count(database) == 2
    database.close()
