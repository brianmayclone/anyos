; Functions as Metal's compiler writes them, for the drawing test. Written by hand.
target datalayout = "e-p:64:64:64-i1:8:8-i8:8:8-i16:16:16-i32:32:32-i64:64:64-f32:32:32-f64:64:64-v16:16:16-v32:32:32-v64:64:64-v96:128:128-v128:128:128-n8:16:32"
target triple = "air64-apple-macosx14.0.0"
%corner = type { <4 x float>, <2 x float>, <4 x float> }

; Corners of 32 bytes in buffer 0: x, y, z, w, then the color. The place in the picture is handed on.
define %corner @corner_from_buffer(ptr addrspace(1) %b, i32 %id, i32 %copy) {
  %i = zext i32 %id to i64
  %p = getelementptr [2 x <4 x float>], ptr addrspace(1) %b, i64 %i
  %a = load <4 x float>, ptr addrspace(1) %p, align 16
  %q = getelementptr i8, ptr addrspace(1) %p, i64 16
  %c = load <4 x float>, ptr addrspace(1) %q, align 16
  %n = uitofp i32 %copy to float
  %x = extractelement <4 x float> %a, i64 0
  %m = fadd float %x, %n
  %r = insertelement <4 x float> %a, float %m, i64 0
  %u = shufflevector <4 x float> %r, <4 x float> poison, <2 x i32> <i32 0, i32 1>
  %h = fmul <2 x float> %u, <float 5.0e-1, float -5.0e-1>
  %t = fadd <2 x float> %h, <float 5.0e-1, float 5.0e-1>
  %1 = insertvalue %corner undef, <4 x float> %r, 0
  %2 = insertvalue %corner %1, <2 x float> %t, 1
  %3 = insertvalue %corner %2, <4 x float> %c, 2
  ret %corner %3
}
; The same from attributes 0 and 3.
define %corner @corner_from_attributes(<2 x float> %a, <4 x float> %c) {
  %x = shufflevector <2 x float> %a, <2 x float> <float 0.0, float 1.0>, <4 x i32> <i32 0, i32 1, i32 2, i32 3>
  %h = fmul <2 x float> %a, <float 5.0e-1, float -5.0e-1>
  %t = fadd <2 x float> %h, <float 5.0e-1, float 5.0e-1>
  %1 = insertvalue %corner undef, <4 x float> %x, 0
  %2 = insertvalue %corner %1, <2 x float> %t, 1
  %3 = insertvalue %corner %2, <4 x float> %c, 2
  ret %corner %3
}
; Opaque colours stay as they are. The conversion to a truth value is what compilers make of (uint)x & 1.
define <4 x float> @plain(<4 x float> %c) {
  %w = extractelement <4 x float> %c, i32 3
  %on = fptoui float %w to i1
  %k = select i1 %on, <4 x float> %c, <4 x float> zeroinitializer
  %each = call <4 x i1> @air.convert.u.v4i1.f.v4f32(<4 x float> %k)
  %r = select <4 x i1> %each, <4 x float> %k, <4 x float> zeroinitializer
  ret <4 x float> %r
}
declare <4 x i1> @air.convert.u.v4i1.f.v4f32(<4 x float>)
declare { <4 x float>, i8 } @air.sample_texture_2d.v4f32(ptr addrspace(1), ptr addrspace(2), <2 x float>, i1, <2 x i32>, i1, float, float, i32)
; The rest of a division brings back what was added before.
declare <4 x float> @air.fast_fmod.v4f32(<4 x float>, <4 x float>)
define <4 x float> @pictured(<2 x float> %t, <4 x float> %c, ptr addrspace(1) %p, ptr addrspace(2) %s) {
  %1 = call { <4 x float>, i8 } @air.sample_texture_2d.v4f32(ptr addrspace(1) %p, ptr addrspace(2) %s, <2 x float> %t, i1 true, <2 x i32> zeroinitializer, i1 false, float 0.0, float 0.0, i32 0)
  %2 = extractvalue { <4 x float>, i8 } %1, 0
  %3 = fmul <4 x float> %2, %c
  %more = fadd <4 x float> %3, <float 4.0, float 4.0, float 4.0, float 4.0>
  %back = call <4 x float> @air.fast_fmod.v4f32(<4 x float> %more, <4 x float> <float 2.0, float 2.0, float 2.0, float 2.0>)
  ret <4 x float> %back
}
; Sums the numbers of the threads of each group through memory of the group.
@sum = internal addrspace(3) global i32 undef, align 4
declare i32 @air.atomic.local.add.u.i32(ptr addrspace(3), i32, i32, i32, i1)
declare i32 @air.atomic.local.load.i32(ptr addrspace(3), i32, i32, i1)
declare void @air.wg.barrier(i32, i32)
; Functions for pointers to any memory, and a pointer that takes another way for each address.
define internal i32 @any(ptr addrspace(4) %p, i64 %k) {
  %a = getelementptr i32, ptr addrspace(4) %p, i64 %k
  %v = load i32, ptr addrspace(4) %a, align 4
  ret i32 %v
}
define internal void @plain_store(ptr %p, i64 %k, i32 %v) {
  %a = getelementptr i32, ptr %p, i64 %k
  %old = call i32 @air.atomic.global.add.u.i32(ptr %a, i32 %v, i32 0, i32 2, i1 true)
  ret void
}
declare i32 @air.atomic.global.add.u.i32(ptr, i32, i32, i32, i1)
define void @group_sum(ptr addrspace(1) %out, ptr addrspace(3) %own, i32 %id, i32 %in, i32 %group, i32 %size) {
  %f = icmp eq i32 %in, 0
  br i1 %f, label %first, label %rest
first:
  store i32 0, ptr addrspace(3) @sum, align 4
  br label %rest
rest:
  %k = zext i32 %in to i64
  %o = getelementptr i32, ptr addrspace(3) %own, i64 %k
  store i32 %id, ptr addrspace(3) %o, align 4
  call void @air.wg.barrier(i32 2, i32 1)
  %j = sub i32 %size, 1
  %l = sub i32 %j, %in
  %kk = zext i32 %l to i64
  %oo = addrspacecast ptr addrspace(3) %own to ptr addrspace(4)
  %v = call i32 @any(ptr addrspace(4) %oo, i64 %kk)
  %u = call i32 @air.atomic.local.add.u.i32(ptr addrspace(3) @sum, i32 %v, i32 0, i32 1, i1 true)
  call void @air.wg.barrier(i32 2, i32 1)
  br i1 %f, label %last, label %end
last:
  %r = call i32 @air.atomic.local.load.i32(ptr addrspace(3) @sum, i32 0, i32 1, i1 true)
  %g = zext i32 %group to i64
  %w = addrspacecast ptr addrspace(1) %out to ptr
  call void @plain_store(ptr %w, i64 %g, i32 %r)
  br label %end
end:
  ret void
}
!air.vertex = !{!0, !10}
!air.fragment = !{!20, !30}
!air.kernel = !{!40}
!0 = !{ptr @corner_from_buffer, !1, !2}
!1 = !{!3, !4, !5}
!3 = !{!"air.position", !"air.arg_type_name", !"float4", !"air.arg_name", !"at"}
!4 = !{!"air.vertex_output", !"generated(1tDv2_f)", !"air.arg_type_name", !"float2", !"air.arg_name", !"t"}
!5 = !{!"air.vertex_output", !"generated(1cDv4_f)", !"air.arg_type_name", !"float4", !"air.arg_name", !"c"}
!2 = !{!6, !7, !8}
!6 = !{i32 0, !"air.buffer", !"air.location_index", i32 0, i32 1, !"air.read", !"air.address_space", i32 1}
!7 = !{i32 1, !"air.vertex_id", !"air.arg_type_name", !"uint"}
!8 = !{i32 2, !"air.instance_id", !"air.arg_type_name", !"uint"}
!10 = !{ptr @corner_from_attributes, !1, !12}
!12 = !{!13, !14}
!13 = !{i32 0, !"air.vertex_input", !"air.location_index", i32 0, i32 1, !"air.arg_type_name", !"float2"}
!14 = !{i32 1, !"air.vertex_input", !"air.location_index", i32 3, i32 1, !"air.arg_type_name", !"float4"}
!20 = !{ptr @plain, !21, !22}
!21 = !{!23}
!23 = !{!"air.render_target", i32 0, i32 0, !"air.arg_type_name", !"float4"}
!22 = !{!24}
!24 = !{i32 0, !"air.fragment_input", !"generated(1cDv4_f)", !"air.center", !"air.perspective", !"air.arg_type_name", !"float4"}
!30 = !{ptr @pictured, !21, !32}
!32 = !{!33, !34, !35, !36}
!33 = !{i32 0, !"air.fragment_input", !"generated(1tDv2_f)", !"air.center", !"air.perspective", !"air.arg_type_name", !"float2"}
!34 = !{i32 1, !"air.fragment_input", !"generated(1cDv4_f)", !"air.center", !"air.perspective", !"air.arg_type_name", !"float4"}
!35 = !{i32 2, !"air.texture", !"air.location_index", i32 1, i32 1, !"air.sample", !"air.arg_type_name", !"texture2d<float, sample>"}
!36 = !{i32 3, !"air.sampler", !"air.location_index", i32 0, i32 1, !"air.arg_type_name", !"sampler"}
!40 = !{ptr @group_sum, !41, !42}
!41 = !{}
!42 = !{!43, !44, !45, !46, !47, !48}
!43 = !{i32 0, !"air.buffer", !"air.location_index", i32 0, i32 1, !"air.read_write", !"air.address_space", i32 1}
!44 = !{i32 1, !"air.buffer", !"air.location_index", i32 2, i32 1, !"air.read_write", !"air.address_space", i32 3}
!45 = !{i32 2, !"air.thread_position_in_grid"}
!46 = !{i32 3, !"air.thread_index_in_threadgroup"}
!47 = !{i32 4, !"air.threadgroup_position_in_grid"}
!48 = !{i32 5, !"air.threads_per_threadgroup"}
