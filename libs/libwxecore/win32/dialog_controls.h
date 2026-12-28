// SPDX-License-Identifier: MIT
// IFileDialogCustomize: the additional controls of a file dialog.
#pragma once
#include <stdint.h>
typedef struct DialogControl DialogControl;
// Part of a dialog object, `vt` is the interface. `owner` is the dialog, it
// counts the references and answers QueryInterface. A dialog and its controls
// belong to one apartment, so there is no lock.
typedef struct {
    const void *const *vt;
    void *owner;
    DialogControl *first;
} DialogControls;
void wxe_dialog_controls_init(DialogControls *, void *owner);
void wxe_dialog_controls_free(DialogControls *);
