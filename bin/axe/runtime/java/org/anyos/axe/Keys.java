package org.anyos.axe;

import android.os.Parcel;
import android.view.InputDevice;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.List;

/** The virtual keyboard, built from Android's own key character map file. */
final class Keys {
    private static InputDevice device;

    static synchronized InputDevice device() {
        if (device == null) device = new InputDevice.Builder().setId(KeyCharacterMap.VIRTUAL_KEYBOARD)
                .setName("Virtual").setDescriptor("axe-virtual").setKeyboardType(InputDevice.KEYBOARD_TYPE_ALPHABETIC)
                .setSources(InputDevice.SOURCE_KEYBOARD).setKeyCharacterMap(map()).build();
        return device;
    }

    private static KeyCharacterMap map() {
        List<int[]> keys = new ArrayList<>();
        List<List<int[]>> behaviors = new ArrayList<>();
        try {
            int[] key = null;
            List<int[]> list = null;
            for (String line : Files.readAllLines(Paths.get("/system/usr/keychars/Virtual.kcm"))) {
                line = line.trim();
                if (line.startsWith("key ") && line.endsWith("{")) {
                    key = new int[] {code(line.substring(4, line.length() - 1)), 0, 0};
                    keys.add(key);
                    behaviors.add(list = new ArrayList<>());
                } else if (line.equals("}")) {
                    key = null;
                } else if (key != null && line.contains(": ")) {
                    int colon = line.indexOf(": ");
                    String value = line.substring(colon + 1).trim();
                    for (String name : line.substring(0, colon).split(",")) {
                        name = name.trim();
                        if (name.equals("label")) key[1] = character(value);
                        else if (name.equals("number")) key[2] = character(value);
                        else {
                            // meta state, character, fallback key, replacement key
                            int[] b = {meta(name), character(value), 0, 0};
                            int word = value.indexOf("fallback ");
                            if (word >= 0) b[2] = code(value.substring(word + 9));
                            word = value.indexOf("replace ");
                            if (word >= 0) b[3] = code(value.substring(word + 8));
                            list.add(0, b);
                        }
                    }
                }
            }
        } catch (java.io.IOException e) {
            throw new IllegalStateException(e);
        }
        Parcel p = Parcel.obtain();
        try {
            p.writeInt(KeyCharacterMap.VIRTUAL_KEYBOARD);
            p.writeInt(1);
            p.writeInt(0);  // Empty file name.
            p.writeInt(KeyCharacterMap.ALPHA);
            p.writeInt(0);
            p.writeInt(keys.size());
            for (int i = 0; i < keys.size(); i++) {
                int[] k = keys.get(i);
                p.writeInt(k[0]);
                p.writeInt(k[1]);
                p.writeInt(k[2] != 0 ? k[2] : digit(behaviors.get(i)));
                for (int[] b : behaviors.get(i)) {
                    p.writeInt(1);
                    for (int v : b) p.writeInt(v);
                }
                p.writeInt(0);
            }
            for (int i = 0; i < 3; i++) p.writeInt(0);
            p.setDataPosition(0);
            return KeyCharacterMap.CREATOR.createFromParcel(p);
        } finally {
            p.recycle();
        }
    }
    /** With the prefix, as Android would take the key 3 for the key with the number 3. */
    private static int code(String name) { return KeyEvent.keyCodeFromString("KEYCODE_" + name.trim()); }
    private static int digit(List<int[]> behaviors) {
        for (int[] b : behaviors) if (b[1] >= '0' && b[1] <= '9') return b[1];
        return 0;
    }
    private static int character(String v) {
        if (!v.startsWith("'")) return 0;
        if (v.charAt(1) != '\\') return v.charAt(1);
        switch (v.charAt(2)) {
            case 'n': return '\n';
            case 't': return '\t';
            case 'u': return Integer.parseInt(v.substring(3, 7), 16);
            default: return v.charAt(2);
        }
    }
    private static int meta(String name) {
        int m = 0;
        if (!name.equals("base")) for (String s : name.split("\\+")) switch (s) {
            case "shift": m |= KeyEvent.META_SHIFT_ON; break;
            case "lshift": m |= KeyEvent.META_SHIFT_ON | KeyEvent.META_SHIFT_LEFT_ON; break;
            case "rshift": m |= KeyEvent.META_SHIFT_ON | KeyEvent.META_SHIFT_RIGHT_ON; break;
            case "alt": m |= KeyEvent.META_ALT_ON; break;
            case "lalt": m |= KeyEvent.META_ALT_ON | KeyEvent.META_ALT_LEFT_ON; break;
            case "ralt": m |= KeyEvent.META_ALT_ON | KeyEvent.META_ALT_RIGHT_ON; break;
            case "ctrl": m |= KeyEvent.META_CTRL_ON; break;
            case "meta": m |= KeyEvent.META_META_ON; break;
            case "sym": m |= KeyEvent.META_SYM_ON; break;
            case "fn": m |= KeyEvent.META_FUNCTION_ON; break;
            case "capslock": m |= KeyEvent.META_CAPS_LOCK_ON; break;
            case "numlock": m |= KeyEvent.META_NUM_LOCK_ON; break;
            default: break;
        }
        return m;
    }
    private Keys() {}
}
