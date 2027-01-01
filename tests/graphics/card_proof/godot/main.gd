# SPDX-License-Identifier: MIT
# A lit scene with shadows, reflections and fog for the free engine Godot 4.
#   godot.exe --path FOLDER --rendering-driver vulkan|d3d12 -- SECONDS HOLD DRIVER SHOW
# Godot takes another driver if the wanted one fails. DRIVER makes that a failure.
# After the test the scene turns on the whole screen for SHOW seconds, for people who watch.
# Says which card draws and how fast, and looks at its own last picture.
extends Node3D

const WARM_UP := 3

var seconds := 6.0
var hold := 3.0
var wanted := ""
var show := 0.0
var showing := false
var before := 0
var longest := 0
var start := 0
var frames := 0
var ring := Node3D.new()
var done := false

func say(text: String) -> void:
	print("PROOF Godot-", RenderingServer.get_current_rendering_driver_name(), " ", text)

func thing(mesh: Mesh, place: Vector3, color: Color, rough: float, metal: float, parent: Node) -> void:
	var look := StandardMaterial3D.new()
	look.albedo_color = color
	look.roughness = rough
	look.metallic = metal
	var node := MeshInstance3D.new()
	node.mesh = mesh
	node.material_override = look
	node.position = place
	parent.add_child(node)

func _ready() -> void:
	var words := OS.get_cmdline_user_args()
	if words.size() > 0: seconds = float(words[0])
	if words.size() > 1: hold = float(words[1])
	if words.size() > 2: wanted = words[2]
	if words.size() > 3: show = float(words[3])
	say("card \"%s\" of %s, %s" % [RenderingServer.get_video_adapter_name(), RenderingServer.get_video_adapter_vendor(),
		RenderingServer.get_video_adapter_api_version()])
	var camera := Camera3D.new()
	add_child(camera)
	camera.look_at_from_position(Vector3(0, 4.5, 9), Vector3(0, 0.6, 0))
	var sun := DirectionalLight3D.new()
	sun.rotation_degrees = Vector3(-50, 35, 0)
	sun.shadow_enabled = true
	add_child(sun)
	var world := Environment.new()
	world.background_mode = Environment.BG_SKY
	world.sky = Sky.new()
	world.sky.sky_material = ProceduralSkyMaterial.new()
	world.ssao_enabled = true
	world.ssr_enabled = true
	world.glow_enabled = true
	world.fog_enabled = true
	world.fog_density = 0.01
	var around := WorldEnvironment.new()
	around.environment = world
	add_child(around)
	var ground := PlaneMesh.new()
	ground.size = Vector2(24, 24)
	thing(ground, Vector3.ZERO, Color(0.35, 0.4, 0.45), 0.25, 0.3, self)
	# In the middle of the picture and red, so the last picture can be judged.
	var middle := SphereMesh.new()
	middle.radius = 1.3
	middle.height = 2.6
	thing(middle, Vector3(0, 1.3, 0), Color(0.9, 0.05, 0.05), 0.6, 0.0, self)
	add_child(ring)
	for i in 60:
		var turn := TAU * i / 60.0
		var box := BoxMesh.new()
		box.size = Vector3(0.35, 0.35 + 0.3 * (i % 5), 0.35)
		thing(box, Vector3(cos(turn) * (4.0 + i % 3), 0.8, sin(turn) * (4.0 + i % 3)), Color.from_hsv(i / 60.0, 0.8, 0.9), 0.3, 0.7, ring)

func cost(scale: float) -> void:
	var view := get_viewport().get_viewport_rid()
	for i in 10: await get_tree().process_frame
	var from := Time.get_ticks_usec()
	var card := 0.0
	var processor := 0.0
	var count := 0
	while Time.get_ticks_usec() - from < 3000000:
		await get_tree().process_frame
		card += RenderingServer.viewport_get_measured_render_time_gpu(view)
		processor += RenderingServer.viewport_get_measured_render_time_cpu(view) + RenderingServer.get_frame_setup_time_cpu()
		count += 1
	say("cost at scale %.2f: %.2f ms for each picture, of it card %.2f ms, processor %.2f ms, %d pictures" % [scale,
		(Time.get_ticks_usec() - from) / 1e3 / count, card / count, processor / count, count])

func _process(delta: float) -> void:
	if showing:
		frames += 1
		# The change to the whole screen belongs to the first pictures.
		var time := Time.get_ticks_usec()
		if frames == WARM_UP: start = time
		if frames > WARM_UP: longest = maxi(longest, time - before)
		before = time
		ring.rotation.y += delta * 0.6
	if done: return
	frames += 1
	# The first pictures translate the shaders. They do not count.
	if frames == WARM_UP: start = Time.get_ticks_usec()
	if frames <= WARM_UP: return
	var took := (Time.get_ticks_usec() - start) / 1e6
	ring.rotation.y = took
	if took < seconds: return
	done = true
	say("speed: %.1f pictures per second, %d in %.1f s" % [(frames - WARM_UP) / took, frames - WARM_UP, took])
	await RenderingServer.frame_post_draw
	var picture := get_viewport().get_texture().get_image()
	var size := picture.get_size()
	var red := picture.get_pixel(size.x / 2, size.y / 2)
	# A small window has fewer points to look at, and so fewer colors.
	var points := ceili(size.x / 8.0) * ceili(size.y / 8.0)
	var colors := {}
	for y in range(0, size.y, 8):
		for x in range(0, size.x, 8):
			colors[picture.get_pixel(x, y).to_rgba32()] = true
	var good := red.r > 0.3 and red.r > 2 * red.g and red.r > 2 * red.b and colors.size() > mini(200, points / 8)
	say("middle %s, %d colors in %dx%d" % [red, colors.size(), size.x, size.y])
	if wanted and wanted != RenderingServer.get_current_rendering_driver_name():
		good = false
		say("FAIL wanted the driver %s" % wanted)
	say("PASS" if good else "FAIL")
	await get_tree().create_timer(hold).timeout
	if good and show > 0:
		DisplayServer.window_set_vsync_mode(DisplayServer.VSYNC_ENABLED)
		DisplayServer.window_set_mode(DisplayServer.WINDOW_MODE_FULLSCREEN)
		frames = 0
		showing = true
		await get_tree().create_timer(show).timeout
		var counted := maxi(frames - WARM_UP, 0)
		var span := maxf((before - start) / 1e6, 0.001)
		say("shown: %.1f pictures per second, longest picture %d ms, %d in %.1f s, %s" % [counted / span, longest / 1000,
			counted, span, get_viewport().get_visible_rect().size])
		# Where the time goes: what the card and the processor need for the 3D picture, once as it
		# is, once with a sixteenth of its points in a window of the same size, and not in step
		# with the monitor. If the small one is not faster, the way to the window is slow.
		showing = false
		DisplayServer.window_set_vsync_mode(DisplayServer.VSYNC_DISABLED)
		RenderingServer.viewport_set_measure_render_time(get_viewport().get_viewport_rid(), true)
		for scale in [1.0, 0.25]:
			get_viewport().scaling_3d_scale = scale
			await cost(scale)
	get_tree().quit(0 if good else 1)
