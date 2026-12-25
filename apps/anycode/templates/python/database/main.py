import books

database = books.connect("books.db")
if books.count(database) == 0:
    books.add(database, "Frankenstein", "Mary Shelley", 1818)
    books.add(database, "The Last Man", "Mary Shelley", 1826)
    books.add(database, "The Time Machine", "H. G. Wells", 1895)

for title, author, year in books.older_than(database, 1890):
    print(f"{year}  {title} by {author}")
print("Open books.db to see all of them.")
database.close()
