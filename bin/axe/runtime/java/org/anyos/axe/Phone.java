package org.anyos.axe;

import android.app.ContentProviderHolder;
import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.pm.ProviderInfo;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import java.util.HashMap;
import java.util.Map;

/**
 * Contacts, calendar, calls and messages. Every device with Android can be
 * asked for them, so apps do not expect that nobody answers. Here the lists
 * are empty, and without the permission the answer is a refusal.
 */
final class Phone extends ContentProvider {
    private static final class Part {
        final String permission;
        /** What apps look for that ask for everything. */
        final String[] columns;
        Phone at;
        Part(String permission, String... columns) { this.permission = permission; this.columns = columns; }
    }
    private static final Map<String, Part> parts = new HashMap<>();
    static {
        Part people = new Part("android.permission.READ_CONTACTS", "_id", "lookup", "display_name", "display_name_alt", "photo_uri",
                "photo_thumb_uri", "photo_id", "has_phone_number", "starred", "contact_id", "raw_contact_id", "mimetype", "data1", "data2", "data3",
                "data4", "account_name", "account_type", "times_contacted", "last_time_contacted");
        Part messages = new Part("android.permission.READ_SMS", "_id", "thread_id", "address", "person", "date", "date_sent", "read", "type",
                "subject", "body", "status", "seen");
        parts.put("com.android.contacts", people);
        parts.put("contacts", people);
        parts.put("call_log", new Part("android.permission.READ_CALL_LOG", "_id", "number", "name", "type", "date", "duration", "new", "countryiso"));
        parts.put("com.android.calendar", new Part("android.permission.READ_CALENDAR", "_id", "calendar_id", "event_id", "title", "description",
                "eventLocation", "dtstart", "dtend", "duration", "allDay", "rrule", "begin", "end", "account_name", "account_type",
                "calendar_displayName", "calendar_color", "calendar_access_level", "ownerAccount", "visible", "isPrimary", "eventTimezone"));
        for (String name : new String[] {"sms", "mms", "mms-sms"}) parts.put(name, messages);
        // Android refuses it to all apps but keyboards, with an empty list.
        parts.put("user_dictionary", new Part(null, "_id", "word", "frequency", "locale", "appid", "shortcut"));
    }
    private final Part part;
    private Phone(Part part) { this.part = part; }

    /** Null if the name stands for something else. */
    static ContentProviderHolder holder(String name) {
        Part part = parts.get(name);
        if (part == null) return null;
        ProviderInfo i = new ProviderInfo();
        i.name = Phone.class.getName();
        i.packageName = "android";
        i.authority = name;
        i.applicationInfo = Packages.app;
        i.processName = Packages.app.processName;
        i.exported = i.enabled = true;
        ContentProviderHolder h = new ContentProviderHolder(i);
        synchronized (part) {
            if (part.at == null) {
                part.at = new Phone(part);
                part.at.attachInfoForTesting(android.app.ActivityThread.currentApplication(), i);
            }
            h.provider = part.at.getIContentProvider();
        }
        h.noReleaseNeeded = true;
        return h;
    }

    private void allow() {
        if (part.permission != null && !Packages.granted.contains(part.permission))
            throw new SecurityException("Permission Denial: this app has no " + part.permission);
    }
    @Override public boolean onCreate() { return true; }
    @Override public Cursor query(Uri u, String[] columns, String where, String[] with, String order) {
        allow();
        return new MatrixCursor(columns != null ? columns : part.columns);
    }
    @Override public String getType(Uri u) { return null; }
    @Override public Uri insert(Uri u, ContentValues v) { allow(); return null; }
    @Override public int delete(Uri u, String where, String[] with) { allow(); return 0; }
    @Override public int update(Uri u, ContentValues v, String where, String[] with) { allow(); return 0; }
}
