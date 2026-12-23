#pragma once
struct Shape { virtual ~Shape(); virtual double area() const = 0; };
struct Circle : Shape { double area() const override; };
struct Counter { static int alive; Counter() { alive++; } ~Counter() { alive--; } };
void throw_circle();
void through(void (*)());
