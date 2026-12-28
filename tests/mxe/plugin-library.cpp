// Its folders are searched in their order: first the one with the copy meant for it.
extern "C" int copy(); extern "C" int which() { return copy(); }
