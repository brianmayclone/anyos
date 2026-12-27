// Uses names of a library that is loaded after it, without saying which.
extern "C" int later_value; extern "C" int later(); extern "C" int first() { return later() + later_value; }
extern "C" int *first_at() { return &later_value; }
