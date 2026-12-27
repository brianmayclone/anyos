extern "C" int first();
extern "C" int later_value = 40; extern "C" int later() { return 2; }
extern "C" int both() { return first(); }
