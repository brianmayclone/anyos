from average import average


def test_average():
    assert average([3, 4, 8]) == 5


def test_nothing():
    assert average([]) == 0
