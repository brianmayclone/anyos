//! Generic functions and trait methods, compiled and then really run.
mod common;

common::runs! {
    plain = 42, r#"#[no_mangle] pub extern "C" fn probe() -> u32 { 40 + 2 }"#;
    generic_identity = 7, r#"fn same<T>(v: T) -> T { v }
        #[no_mangle] pub extern "C" fn probe() -> u32 { same::<u32>(3) + same(4u32) }"#;
    two_types_same_return = 11, r#"
        trait Size { fn size(self) -> u32; }
        impl Size for u8 { fn size(self) -> u32 { 1 } }
        impl Size for u32 { fn size(self) -> u32 { 10 } }
        fn of<T: Size>(v: T) -> u32 { v.size() }
        #[no_mangle] pub extern "C" fn probe() -> u32 { of(5u8) + of(5u32) }"#;
    constant_of_parameter = 14, r#"
        trait Size { const LEN: u32; }
        impl Size for u8 { const LEN: u32 = 3; }
        impl Size for i32 { const LEN: u32 = 11; }
        fn len<T: Size>(v: T) -> u32 { T::LEN }
        #[no_mangle] pub extern "C" fn probe() -> u32 { len(5u8) + len(5i32) }"#;
    generic_calls_generic = 10, r#"
        trait Size { fn size(self) -> u32; }
        impl Size for u32 { fn size(self) -> u32 { self * 2 } }
        fn inner<T: Size>(v: T) -> u32 { v.size() }
        fn outer<T: Size>(v: T) -> u32 { inner(v) }
        #[no_mangle] pub extern "C" fn probe() -> u32 { outer(5u32) }"#;
    generic_method = 9, r#"
        trait Size { fn size(self) -> u32; }
        impl Size for u16 { fn size(self) -> u32 { 4 } }
        struct Sum { all: u32 }
        impl Sum { fn add<T: Size>(&mut self, v: T) -> u32 { self.all += v.size(); self.all } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let mut s = Sum { all: 5 }; s.add(1u16) }"#;
    method_on_a_number = 21, r#"
        trait Size { fn size(self) -> u32; }
        impl Size for u32 { fn size(self) -> u32 { self + 1 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a: u32 = 20; a.size() }"#;
    function_of_parameter = 12, r#"
        trait Make { fn make() -> u32; }
        impl Make for u8 { fn make() -> u32 { 5 } }
        impl Make for u16 { fn make() -> u32 { 7 } }
        fn both<A: Make, B: Make>(_a: A, _b: B) -> u32 { A::make() + B::make() }
        #[no_mangle] pub extern "C" fn probe() -> u32 { both(1u8, 2u16) }"#;
    parameter_of_impl = 33, r#"
        trait Size { fn size(&self) -> u32; }
        impl Size for u8 { fn size(&self) -> u32 { 3 } }
        impl Size for u32 { fn size(&self) -> u32 { *self } }
        struct Pack<T> { one: T }
        impl<T: Size> Pack<T> { fn size(&self) -> u32 { self.one.size() } }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let a = Pack { one: 9u8 }; let b = Pack { one: 30u32 };
            a.size() + b.size()
        }"#;
    in_a_module = 8, r#"
        mod tools {
            pub trait Size { fn size(self) -> u32; }
            impl Size for u32 { fn size(self) -> u32 { self * 2 } }
            pub fn of<T: Size>(v: T) -> u32 { v.size() }
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 { tools::of(4u32) }"#;
    structs = 50, r#"
        trait Area { fn area(&self) -> u32; }
        struct Square { a: u32 }
        struct Rect { a: u32, b: u32 }
        impl Area for Square { fn area(&self) -> u32 { self.a * self.a } }
        impl Area for Rect { fn area(&self) -> u32 { self.a * self.b } }
        fn twice<T: Area>(v: &T) -> u32 { v.area() * 2 }
        #[no_mangle] pub extern "C" fn probe() -> u32 { twice(&Square { a: 1 }) + twice(&Rect { a: 4, b: 6 }) }"#;
    two_closures = 9, r#"
        fn a() -> u32 { let f = |v: u32| v + 1; f(1) }
        fn b() -> u32 { let f = |v: u32| v + 5; f(2) }
        #[no_mangle] pub extern "C" fn probe() -> u32 { a() + b() }"#;
}
