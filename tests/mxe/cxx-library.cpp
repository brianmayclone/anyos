// A library of the C++ test. Exceptions and types cross its border.
#include "cxx.h"
Shape::~Shape() {}
double Circle::area() const { return 3; }
void throw_circle() { throw Circle(); }
void through(void (*f)()) { Counter c; f(); }
int Counter::alive = 0;
