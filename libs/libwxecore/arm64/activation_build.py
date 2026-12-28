# SPDX-License-Identifier: MIT
"""Reuse PE32+ class factories, threading checks and stream persistence."""
from security_build import section


def build(work, src, cc, run):
    com = (src / 'com.c').read_text()
    service = (src / 'win32/com_service.h').read_text()
    query = section(service, 'static long class_string(', 'typedef u32 (*ClassSource)')
    query = query.replace('const uint16_t *key,', 'uintptr_t key,').replace(
        'RegGetValueW(0x80000000u, key,', 'RegGetValueW(key, NULL,')
    (work / 'activation_shared.h').write_text('\n'.join((
        section(com, 'uintptr_t WIN(CoLoadLibrary,', 'typedef struct {'),
        section(com, 'static unsigned char busy;', '// In-process calls').replace('"pause"', '"yield"'),
        section(com, 'typedef struct Object Object;', 'typedef struct {\n    Guid id;'),
        query, section(com, 'static int model_is(', '// Keep one loader reference'),
    )))
    server = section(com, 'static u32 inproc_class(const Guid *id,', '#include "custom_marshal.h"')
    # No manifest activation or inter-apartment proxy is available here.
    server = server.replace(section(server, '    ManifestClass declared;', '    if (StringFromGUID2'), '')
    server = server.replace(section(server, '    long err = manifest', '    if (!((path[0]'), '''
    long err = registration(key, path, model);
    if (err == 2 || err == 3) return CLASS_NOT_REG;
    if (err) return activation_error(err);
''')
    server = server.replace(section(server, '    if (!manifest)', '    if (err || !model[0])'), '')
    for model in ('MAIN', 'APARTMENT', 'FREE'):
        server = server.replace(f'inproc_elsewhere(id, iid, out, MODEL_{model})', 'NOT_IMPL')
    (work / 'activation_server.h').write_text(server)
    create = section(com, 'uint32_t WIN(CoCreateInstance,', '#include "win32/com_stream.h"')
    (work / 'activation_create.h').write_text('\n'.join(
        line for line in create.splitlines() if 'com_failed(' not in line))
    run(*cc, '-I', work, src / 'arm64/activation.c', '-o', work / 'activation.obj')
