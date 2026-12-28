;; wat2wasm tests/both_ways.wat -o tests/both_ways.wasm
(module
  (import "host" "check" (func $check (param i32) (result i32)))
  (memory (export "memory") 1 4)
  (table 4 funcref)
  (elem (i32.const 0) $double $half $check)
  (global $count (mut i64) (i64.const 0))
  (type $one (func (param i32) (result i32)))
  (func $double (param i32) (result i32) (i32.shl (local.get 0) (i32.const 1)))
  (func $half (param i32) (result i32) (i32.div_s (i32.const 1000) (local.get 0)))

  ;; A sieve: loops, bytes in memory, and a sum.
  (func (export "primes") (param $n i32) (result i32) (local $i i32) (local $j i32) (local $sum i32)
    (memory.fill (i32.const 0) (i32.const 0) (local.get $n))
    (local.set $i (i32.const 2))
    (block $done (loop $next
      (br_if $done (i32.ge_u (local.get $i) (local.get $n)))
      (if (i32.eqz (i32.load8_u (local.get $i))) (then
        (local.set $sum (i32.add (local.get $sum) (local.get $i)))
        (local.set $j (i32.mul (local.get $i) (i32.const 2)))
        (block $out (loop $mark
          (br_if $out (i32.ge_u (local.get $j) (local.get $n)))
          (i32.store8 (local.get $j) (i32.const 1))
          (local.set $j (i32.add (local.get $j) (local.get $i)))
          (br $mark)))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $next)))
    (local.get $sum))

  ;; Calls through the table in a loop, with values that have to survive.
  (func (export "through") (param $which i32) (param $n i32) (result i32) (local $sum i32) (local $x f64)
    (loop $again
      (local.set $sum (i32.add (local.get $sum) (call_indirect (type $one) (local.get $n) (local.get $which))))
      (local.set $x (f64.add (local.get $x) (f64.convert_i32_s (local.get $sum))))
      (global.set $count (i64.add (global.get $count) (i64.const 1)))
      (local.set $n (i32.sub (local.get $n) (i32.const 1)))
      (br_if $again (i32.ge_s (local.get $n) (i32.const 0))))
    (i32.add (i32.trunc_f64_s (local.get $x)) (i32.wrap_i64 (global.get $count))))

  (func $deep (export "deep") (param i32) (result i32)
    (if (result i32) (local.get 0)
      (then (i32.add (i32.const 1) (call $deep (i32.sub (local.get 0) (i32.const 1)))))
      (else (i32.const 0))))

  ;; The memory moves while its bytes are in use.
  (func (export "grow") (param $by i32) (result i32) (local $old i32)
    (i32.store (i32.const 60000) (i32.const 77))
    (local.set $old (memory.grow (local.get $by)))
    (i32.store (i32.sub (i32.mul (memory.size) (i32.const 65536)) (i32.const 4)) (i32.const 5))
    (i32.add (i32.mul (local.get $old) (i32.const 1000))
      (i32.add (i32.load (i32.const 60000)) (i32.load (i32.sub (i32.mul (memory.size) (i32.const 65536)) (i32.const 4))))))

  (func (export "read") (param i32) (result i32) (i32.load offset=65530 (local.get 0)))

  ;; A small machine with a jump table that goes back.
  (func (export "states") (param $state i32) (result i32) (local $steps i32)
    (loop $again
      (local.set $steps (i32.add (local.get $steps) (i32.const 1)))
      (block $c (block $b (block $a
        (br_table $a $b $again $c (local.get $state)))
        (local.set $state (i32.const 1)) (br $again))
        (local.set $state (i32.const 9)) (br $again)))
    (local.get $steps))

  (func (export "smallest") (param i32) (result i32) (i32.div_s (i32.const -2147483648) (local.get 0)))
  (func (export "less") (param f64 f64) (result i32)
    (i32.or (f64.lt (local.get 0) (local.get 1)) (i32.shl (f64.ne (local.get 0) (local.get 1)) (i32.const 1))))
  (func (export "forever") (loop $again (br $again))))
