from average import average


def main():
    values = [3, 4, 8]
    for number, value in enumerate(values, start=1):
        print(f"Value {number}: {value}")
    print(f"Average: {average(values):g}")


if __name__ == "__main__":
    main()
