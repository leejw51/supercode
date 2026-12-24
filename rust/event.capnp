@0xa2f45b8a67d2e959;
struct Event {
  unixTime @0 :UInt64;
  item @1 :Text;
}

struct Turn {
  prompt @0 :Text;
  images @1 :List(Data);
}
struct Reply {
  output @0 :Text;
  success @1 :Bool;
  cwd @2 :Text;
  usage @3 :Text;
}
