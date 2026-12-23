// Finds places for views that follow rules of different importance.
#pragma once
// sum(factor * variable) + constant, compared with 0.
typedef struct { struct { int variable; double factor; } term[6]; int terms; double constant; int relation; float priority; } Rule; // relation: -1 at most, 0 equal, 1 at least
enum { REQUIRED = 1000 };
// `x` holds the present values and takes the new ones. Rules of a higher
// priority win; what no rule decides stays near its present value.
// Returns how many required rules contradict others.
int rules_solve(int n, double *x, const Rule *rules, int count);
