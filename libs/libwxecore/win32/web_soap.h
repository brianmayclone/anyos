// SPDX-License-Identifier: MIT
// SOAP messages, request channels over HTTP and service proxies.
typedef uintptr_t Handle;
Handle WinHttpOpen(const u16 *, u32, const u16 *, const u16 *, u32);
Handle WinHttpConnect(Handle, const u16 *, u16, u32);
Handle WinHttpOpenRequest(Handle, const u16 *, const u16 *, const u16 *, const u16 *, const u16 **, u32);
int WinHttpAddRequestHeaders(Handle, const u16 *, u32, u32);
int WinHttpSetOption(Handle, u32, const void *, u32);
int WinHttpSetTimeouts(Handle, int, int, int, int);
int WinHttpSendRequest(Handle, const u16 *, u32, const void *, u32, u32, uintptr_t);
int WinHttpReceiveResponse(Handle, void *);
int WinHttpQueryHeaders(Handle, u32, const u16 *, void *, u32 *, u32 *);
int WinHttpReadData(Handle, void *, u32, u32 *);
int WinHttpCloseHandle(Handle);
DISPATCH_IMPORT u32 GetLastError(void);
uint8_t SystemFunction036(void *, u32);

enum { SOAP_1_1 = 1, SOAP_1_2, SOAP_NONE };
enum { ADDRESSING_0_9 = 1, ADDRESSING_1_0, ADDRESSING_TRANSPORT };
enum { MESSAGE_EMPTY = 1, MESSAGE_INITIALIZED, MESSAGE_READING, MESSAGE_WRITING, MESSAGE_DONE };
enum { CREATED, OPENING, CHANNEL_OPEN = 3, CHANNEL_FAULTED, CHANNEL_CLOSING, CHANNEL_CLOSED };
enum { PROXY_OPEN = 2, PROXY_CLOSED = 4, PROXY_FAULTED };
enum { ENCODE_UTF8 = 5, ENCODE_RAW = 8, ABORTED = 0x803d0004 };

typedef struct { Name *action; Element *element; } MessageDescription;
typedef struct { u32 type; u16 input, output; } Parameter;
typedef struct {
    u32 version;
    MessageDescription *input, *output;
    u32 input_options, output_options;
    u16 count;
    Parameter *parameters;
    void *stub;
    u32 style;
} Operation;
typedef struct { u32 type; Property *properties; u32 count; } SecurityBinding;
typedef struct { SecurityBinding **bindings; u32 binding_count; Property *properties; u32 count; } Security;
typedef struct Header { struct Header *next; Name name; Wide value; } Header;
typedef struct CustomHeader { struct CustomHeader *next; XmlBuffer *xml; } CustomHeader;

typedef struct {
    u32 state, envelope, addressing;
    WebHeap *heap;
    Name action, to, id;
    CustomHeader *custom;
    Header *sent, *received;  // mapped to HTTP headers
    XmlBuffer *headers;
    Reader *reader;
    Writer *writer;
    int fault, raw;
    u8 *data;
} Message;
typedef struct {
    u32 values[50];
    u32 state;
    Wide url;
    WebHeap *heap;
    Handle session, connection, request;
    u16 *path;
    int secure, tls;
    volatile int aborted;
} Channel;
typedef struct { Channel *channel; u32 state, timeout; } Proxy;

static const Name soap_ns[] = {{0}, NAME("http://schemas.xmlsoap.org/soap/envelope/"), NAME("http://www.w3.org/2003/05/soap-envelope"), {0}};
static const Name address_ns[] = {{0}, NAME("http://schemas.xmlsoap.org/ws/2004/08/addressing"), NAME("http://www.w3.org/2005/08/addressing"), {0}};
static const Name empty_name;

static u32 narrow(WebHeap *h, const u16 *s, u32 n, Name *out, WebError *e) {
    u32 cp;
    *out = (Name){0};
    TRY(alloc(h, (size_t)n * 3 + 1, &out->bytes, e));
    for (u32 j = 0; j < n;) {
        int k = decode16(s + j, n - j, &cp);
        if (k < 0) return FORMAT("The text is not valid UTF-16.");
        out->length += encode8(cp, out->bytes + out->length);
        j += k;
    }
    return 0;
}
// A header value of one of the text types.
static u32 header_text(WebHeap *h, u32 type, u32 option, const void *p, u32 size, Name *out, WebError *e) {
    int pointer = option == WRITE_POINTER || option == WRITE_NILLABLE_POINTER;
    u32 need = scalar_size(type), n = 0;
    if (option - 1 > 3 || !p || size != (pointer ? sizeof(void *) : need)) return bad_argument(e);
    if (pointer && !is_pointer(type)) p = *(const void *const *)p;
    if (!p) return bad_argument(e);
    if (type == T_XML_STRING) return copy_name(h, p, out, e);
    if (type == T_STRING) return narrow(h, ((const Wide *)p)->chars, ((const Wide *)p)->length, out, e);
    if (type == T_ENDPOINT) return narrow(h, ((const Endpoint *)p)->url.chars, ((const Endpoint *)p)->url.length, out, e);
    if (type != T_WSZ) return fail(e, WS_UNSUPPORTED, "The type of the header is not supported.");
    const u16 *s = *(const u16 *const *)p;
    while (s && s[n]) ++n;
    return narrow(h, s, n, out, e);
}

// Messages
static void clear_message(Message *m) {
    WsResetHeap(m->heap, NULL);
    clear_input(m->reader);
    clear_output(m->writer);
    give(m->data);
    m->data = NULL;
    m->action = m->to = m->id = (Name){0};
    m->custom = NULL;
    m->sent = m->received = NULL;
    m->headers = NULL;
    m->fault = 0;
    m->state = MESSAGE_EMPTY;
}
void WIN(WsFreeMessage, 4) WsFreeMessage(Message *m) {
    if (!m) return;
    if (m->heap) clear_message(m);
    WsFreeReader(m->reader);
    WsFreeWriter(m->writer);
    WsFreeHeap(m->heap);
    give(m);
}
API(WsCreateMessage, 24) WsCreateMessage(u32 envelope, u32 addressing, const Property *props, u32 count, Message **out, WebError *e) {
    if (!out || envelope - 1 > 2 || addressing - 1 > 2 || (count && !props)) return bad_argument(e);
    if (envelope == SOAP_NONE && addressing != ADDRESSING_TRANSPORT) return bad_argument(e);
    *out = NULL;
    Message *m = take(sizeof *m);
    if (!m) return no_memory(e);
    u32 depth = 256;
    Property deep = {0, &depth, 4};
    m->state = MESSAGE_EMPTY;
    m->envelope = envelope;
    m->addressing = addressing;
    u32 hr = WsCreateHeap(64u << 20, 0, NULL, 0, &m->heap, e);
    if (!failed(hr)) hr = WsCreateReader(&deep, 1, &m->reader, e);
    if (!failed(hr)) hr = WsCreateWriter(&deep, 1, &m->writer, e);
    if (failed(hr)) return WsFreeMessage(m), hr;
    *out = m;
    return 0;
}
API(WsCreateMessageForChannel, 20) WsCreateMessageForChannel(Channel *c, const Property *props, u32 count, Message **out, WebError *e) {
    if (!c) return bad_argument(e);
    TRY(WsCreateMessage(c->values[5], c->values[6], props, count, out, e));
    (*out)->raw = c->values[4] == ENCODE_RAW;
    return 0;
}
API(WsResetMessage, 8) WsResetMessage(Message *m, WebError *e) { return m ? clear_message(m), 0 : bad_argument(e); }
API(WsInitializeMessage, 16) WsInitializeMessage(Message *m, u32 kind, Message *source, WebError *e) {
    if (!m || kind > 4) return bad_argument(e);
    if (m->state != MESSAGE_EMPTY) return fail(e, WS_OPERATION, "The message is in use.");
    if (kind != 0 && kind != 2) return fail(e, WS_UNSUPPORTED, "Only blank and request messages are supported.");
    if (kind == 2 && m->addressing != ADDRESSING_TRANSPORT) {
        u8 id[16];
        char text[48];
        if (!SystemFunction036(id, sizeof id)) return fail(e, WS_SECURITY, "There are no random numbers.");
        id[6] = (id[6] & 15) | 0x40;
        id[8] = (id[8] & 63) | 0x80;
        int n = _snprintf(text, sizeof text, "urn:uuid:%02x%02x%02x%02x-%02x%02x-%02x%02x-%02x%02x-%02x%02x%02x%02x%02x%02x", id[0], id[1], id[2],
                          id[3], id[4], id[5], id[6], id[7], id[8], id[9], id[10], id[11], id[12], id[13], id[14], id[15]);
        Name name = {n, (u8 *)text, 0, 0};
        TRY(copy_name(m->heap, &name, &m->id, e));
    }
    m->state = MESSAGE_INITIALIZED;
    return 0;
}
static u32 writable(Message *m, WebError *e) {
    if (!m) return bad_argument(e);
    return m->state == MESSAGE_INITIALIZED ? 0 : fail(e, WS_OPERATION, "The headers of the message cannot change now.");
}
API(WsSetHeader, 28) WsSetHeader(Message *m, u32 header, u32 type, u32 option, const void *value, u32 size, WebError *e) {
    TRY(writable(m, e));
    Name *to = header == 1 ? &m->action : header == 2 ? &m->to : header == 3 ? &m->id : NULL;
    if (!to) return header - 1 < 7 ? fail(e, WS_UNSUPPORTED, "The header is not supported.") : bad_argument(e);
    return header_text(m->heap, type, option, value, size, to, e);
}
API(WsAddCustomHeader, 28) WsAddCustomHeader(Message *m, const Element *d, u32 option, const void *value, u32 size, u32 attributes, WebError *e) {
    Writer *w;
    TRY(writable(m, e));
    if (!d || m->envelope == SOAP_NONE) return bad_argument(e);
    CustomHeader *item, **last = &m->custom;
    TRY(alloc(m->heap, sizeof *item, &item, e));
    *item = (CustomHeader){0};
    TRY(WsCreateXmlBuffer(m->heap, NULL, 0, &item->xml, e));
    TRY(WsCreateWriter(NULL, 0, &w, e));
    u32 hr = WsSetOutputToBuffer(w, item->xml, NULL, 0, e);
    if (!failed(hr)) hr = WsWriteStartElement(w, NULL, d->local, d->ns, e);
    if (!failed(hr) && attributes & 1) {
        const Name prefix = NAME("s"), local = NAME("mustUnderstand");
        hr = WsWriteStartAttribute(w, &prefix, &local, soap_ns + m->envelope, 0, e);
        if (!failed(hr)) hr = write_utf8(w, (const u8 *)"1", 1, e);
        if (!failed(hr)) hr = WsWriteEndAttribute(w, e);
    }
    if (!failed(hr)) hr = write_type(w, MAP_ELEMENT, d->type, d->description, option, value, size, e);
    if (!failed(hr)) hr = WsWriteEndElement(w, e);
    WsFreeWriter(w);
    if (failed(hr)) return hr;
    while (*last) last = &(*last)->next;
    *last = item;
    return 0;
}
static int same_header(const Name *a, const Name *b) {
    if (a->length != b->length) return 0;
    for (u32 j = 0; j < a->length; ++j) {
        u8 x = a->bytes[j], y = b->bytes[j];
        if (x != y && ((x | 32) != (y | 32) || (x | 32) - 'a' > 25u)) return 0;
    }
    return 1;
}
static u32 add_header(WebHeap *h, Header **list, const Name *name, const Name *value, WebError *e) {
    Header *item;
    TRY(alloc(h, sizeof *item, &item, e));
    *item = (Header){0};
    TRY(copy_name(h, name, &item->name, e));
    TRY(widen(h, value->bytes, value->length, &item->value, e));
    while (*list) list = &(*list)->next;
    *list = item;
    return 0;
}
API(WsAddMappedHeader, 28) WsAddMappedHeader(Message *m, const Name *name, u32 type, u32 option, const void *value, u32 size, WebError *e) {
    Name text;
    TRY(writable(m, e));
    if (!name || !name->length) return bad_argument(e);
    TRY(header_text(m->heap, type, option, value, size, &text, e));
    // A line break would start another header.
    for (u32 j = 0; j < name->length; ++j)
        if (name->bytes[j] <= ' ' || name->bytes[j] == ':' || name->bytes[j] > 126) return bad_argument(e);
    for (u32 j = 0; j < text.length; ++j)
        if (text.bytes[j] < ' ' && text.bytes[j] != '\t') return bad_argument(e);
    return add_header(m->heap, &m->sent, name, &text, e);
}
API(WsGetMappedHeader, 40) WsGetMappedHeader(Message *m, const Name *name, u32 repeating, u32 index, u32 type, u32 option, WebHeap *h, void *out, u32 size, WebError *e) {
    if (!m || !name || !out || repeating - 1 > 1 || option - 1 > 4) return bad_argument(e);
    if (m->state != MESSAGE_READING && m->state != MESSAGE_DONE) return fail(e, WS_OPERATION, "The message was not received.");
    int pointer = option >= READ_POINTER && option <= READ_NILLABLE_POINTER;
    u32 need = scalar_size(type);
    if (!need || size != (pointer ? sizeof(void *) : need)) return bad_argument(e);
    clear(out, size);
    for (Header *i = m->received; i; i = i->next) {
        if (!same_header(&i->name, name) || (repeating == 1 && index--)) continue;
        Name text;
        void *to = out;
        TRY(narrow(m->heap, i->value.chars, i->value.length, &text, e));
        if (pointer && !is_pointer(type)) TRY(alloc(h, need, &to, e));
        if (type == T_QNAME) return bad_argument(e);
        TRY(parse_scalar(NULL, type, NULL, text, h, to, e));
        if (to != out) *(void **)out = to;
        return 0;
    }
    return option == READ_OPTIONAL ? 0 : VALUE("A required header is missing.");
}
API(WsGetMessageProperty, 20) WsGetMessageProperty(Message *m, u32 id, void *out, u32 size, WebError *e) {
    if (!m || !out) return bad_argument(e);
    void *pointer = id == 1 ? (void *)m->heap : id == 4 ? (void *)m->headers : id == 6 ? (void *)m->reader : id == 7 ? (void *)m->writer : NULL;
    if (id == 1 || id == 4 || id == 6 || id == 7) {
        if (size != sizeof(void *)) return bad_argument(e);
        if ((id == 6 && m->state != MESSAGE_READING) || (id == 7 && m->state != MESSAGE_WRITING) || m->state == MESSAGE_EMPTY)
            return fail(e, WS_OPERATION, "The message has no such property now.");
        *(void **)out = pointer;
        return 0;
    }
    if (size != 4) return bad_argument(e);
    if (id == 0) *(u32 *)out = m->state;
    else if (id == 2) *(u32 *)out = m->envelope;
    else if (id == 3) *(u32 *)out = m->addressing;
    else if (id == 8) *(u32 *)out = m->to.length != 0;
    else if (id == 12) *(u32 *)out = m->fault;
    else return bad_argument(e);
    return 0;
}
static u32 write_address(Writer *w, const Message *m, const Name *local, const Name *text, int must, WebError *e) {
    const Name prefix = NAME("a"), soap = NAME("s"), understand = NAME("mustUnderstand");
    if (!text->length) return 0;
    TRY(WsWriteStartElement(w, &prefix, local, address_ns + m->addressing, e));
    if (must) {
        TRY(WsWriteStartAttribute(w, &soap, &understand, soap_ns + m->envelope, 0, e));
        TRY(write_utf8(w, (const u8 *)"1", 1, e));
        TRY(WsWriteEndAttribute(w, e));
    }
    TRY(write_utf8(w, text->bytes, text->length, e));
    return WsWriteEndElement(w, e);
}
static u32 start_envelope(Message *m, WebError *e) {
    const Name s = NAME("s"), envelope = NAME("Envelope"), header = NAME("Header"), body = NAME("Body"), action = NAME("Action"),
               to = NAME("To"), id = NAME("MessageID");
    const u32 memory = 1;
    Writer *w = m->writer;
    TRY(WsSetOutput(w, NULL, &memory, NULL, 0, e));
    w->raw = m->raw;
    if (m->envelope != SOAP_NONE) {
        const Name *ns = soap_ns + m->envelope;
        TRY(WsWriteStartElement(w, &s, &envelope, ns, e));
        if (m->custom || m->addressing != ADDRESSING_TRANSPORT) {
            TRY(WsWriteStartElement(w, &s, &header, ns, e));
            if (m->addressing != ADDRESSING_TRANSPORT) {
                TRY(write_address(w, m, &action, &m->action, 1, e));
                TRY(write_address(w, m, &id, &m->id, 0, e));
                TRY(write_address(w, m, &to, &m->to, 1, e));
            }
            for (CustomHeader *c = m->custom; c; c = c->next) TRY(WsWriteXmlBuffer(w, c->xml, e));
            TRY(WsWriteEndElement(w, e));
        }
        TRY(WsWriteStartElement(w, &s, &body, ns, e));
    } else w->fragment = 1;
    m->state = MESSAGE_WRITING;
    return 0;
}
static u32 end_envelope(Message *m, WebError *e) {
    if (m->envelope != SOAP_NONE) {
        TRY(WsWriteEndElement(m->writer, e));
        TRY(WsWriteEndElement(m->writer, e));
    }
    return begin_content(m->writer, e);
}
// Position the reader on the first node in the body.
static u32 open_envelope(Message *m, u8 *data, u32 size, WebError *e) {
    const struct { u32 type; void *data; u32 size; } input = {1, data, size};
    const Name envelope = NAME("Envelope"), header = NAME("Header"), body = NAME("Body"), fault = NAME("Fault");
    Reader *r = m->reader;
    int found;
    TRY(WsSetInput(r, NULL, &input.type, NULL, 0, e));
    r->raw = m->raw;
    m->state = MESSAGE_READING;
    if (m->envelope == SOAP_NONE) return 0;
    const Name *ns = soap_ns + m->envelope;
    TRY(WsReadToStartElement(r, &envelope, ns, NULL, e));
    TRY(next(r, e));
    TRY(WsReadToStartElement(r, &header, ns, &found, e));
    if (found) TRY(read_buffer(r, m->heap, 0, &m->headers, e));
    TRY(WsReadToStartElement(r, &body, ns, NULL, e));
    TRY(next(r, e));
    TRY(WsReadToStartElement(r, &fault, ns, &found, e));
    m->fault = found;
    return 0;
}

// Faults
static u32 fault_code(Reader *r, WebHeap *h, const Name *ns, FaultCode **out, u32 depth, WebError *e) {
    const Name value = NAME("Value"), sub = NAME("Subcode");
    int found;
    if (depth > 8) return VALUE("The fault has too many codes.");
    TRY(alloc(h, sizeof **out, out, e));
    **out = (FaultCode){0};
    TRY(next(r, e));
    TRY(WsReadToStartElement(r, &value, ns, NULL, e));
    TRY(read_type(r, MAP_ELEMENT, T_QNAME, NULL, READ_VALUE, h, &(*out)->value, sizeof(QName), e));
    TRY(WsReadToStartElement(r, &sub, ns, &found, e));
    if (found) TRY(fault_code(r, h, ns, &(*out)->sub, depth + 1, e));
    return WsReadEndElement(r, e);
}
static u32 fault_reason(Reader *r, WebHeap *h, FaultReason *out, WebError *e) {
    for (u32 j = 0; j < r->count; ++j)
        if (is(&r->held[j].local, "lang")) TRY(widen(h, r->held[j].value.value.bytes, r->held[j].value.value.length, &out->language, e));
    return read_type(r, MAP_ELEMENT, T_STRING, NULL, READ_VALUE, h, &out->text, sizeof out->text, e);
}
// The reader is on the Fault element of either SOAP version.
static u32 read_fault(Reader *r, WebHeap *h, void *out, WebError *e) {
    Fault *f = out;
    Name ns = r->stack[r->depth - 1].ns;
    int modern = same(&ns, soap_ns + SOAP_1_2);
    const Name *inner = modern ? &ns : &empty_name;
    const Name text = NAME("Text");
    TRY(next(r, e));
    for (;;) {
        TRY(to_content(r, e));
        if (r->type != NODE_ELEMENT) break;
        const Name *local = &r->stack[r->depth - 1].local;
        if (!element_is(r, NULL, inner)) TRY(WsSkipNode(r, e));
        else if (modern && is(local, "Code") && !f->code) TRY(fault_code(r, h, &ns, &f->code, 0, e));
        else if (!modern && is(local, "faultcode") && !f->code) {
            TRY(alloc(h, sizeof *f->code, &f->code, e));
            *f->code = (FaultCode){0};
            TRY(read_type(r, MAP_ELEMENT, T_QNAME, NULL, READ_VALUE, h, &f->code->value, sizeof(QName), e));
        } else if (is(local, modern ? "Reason" : "faultstring") && !f->reasons) {
            FaultReason list[16] = {{{0}}};
            if (!modern) TRY(fault_reason(r, h, list + f->count++, e));
            else {
                TRY(next(r, e));
                for (int found;;) {
                    TRY(WsReadToStartElement(r, &text, &ns, &found, e));
                    if (!found) break;
                    if (f->count == COUNT(list)) return VALUE("The fault has too many reasons.");
                    TRY(fault_reason(r, h, list + f->count++, e));
                }
                TRY(WsReadEndElement(r, e));
            }
            if (f->count) TRY(alloc(h, f->count * sizeof *list, &f->reasons, e));
            copy(f->reasons, list, f->count * sizeof *list);
        } else if (is(local, modern ? "Role" : "faultactor")) TRY(read_type(r, MAP_ELEMENT, T_STRING, NULL, READ_VALUE, h, &f->actor, sizeof f->actor, e));
        else if (modern && is(local, "Node")) TRY(read_type(r, MAP_ELEMENT, T_STRING, NULL, READ_VALUE, h, &f->node, sizeof f->node, e));
        else if (is(local, modern ? "Detail" : "detail") && !f->detail) TRY(read_buffer(r, h, 0, &f->detail, e));
        else TRY(WsSkipNode(r, e));
    }
    return WsReadEndElement(r, e);
}
// Keep the fault in the error object and report that one was received.
static u32 receive_fault(Message *m, WebError *e) {
    if (!e) return WS_FAULT;
    WebHeap *h;
    Fault *f;
    TRY(WsCreateHeap(16u << 20, 0, NULL, 0, &h, e));
    u32 hr = alloc(h, sizeof *f, &f, e);
    if (!failed(hr)) {
        *f = (Fault){0};
        hr = read_fault(m->reader, h, f, e);
    }
    if (!failed(hr) && m->headers) {
        // The header buffer moves to the heap that lives with the error.
        XmlBuffer *b;
        hr = alloc(h, sizeof *b, &b, e);
        if (!failed(hr)) {
            *b = (XmlBuffer){h, NULL, m->headers->size};
            hr = alloc(h, b->size, &b->data, e);
            if (!failed(hr)) copy(b->data, m->headers->data, b->size), e->header = b;
        }
    }
    if (failed(hr)) {
        e->header = NULL;
        return WsFreeHeap(h), hr;
    }
    WsFreeHeap(e->heap);
    e->heap = h;
    e->fault = f;
    if (f->count) add_message(e, f->reasons->text.chars, f->reasons->text.length);
    return fail(e, WS_FAULT, "The endpoint returned a fault.");
}
API(WsGetFaultErrorProperty, 16) WsGetFaultErrorProperty(WebError *e, u32 id, void *out, u32 size) {
    if (!e || !out || id > 2 || size != (id == 1 ? sizeof(Name) : sizeof(void *))) return WS_ARG;
    if (id == 0) *(Fault **)out = e->fault;
    else if (id == 1) *(Name *)out = e->action;
    else *(XmlBuffer **)out = e->header;
    return 0;
}
API(WsGetFaultErrorDetail, 24) WsGetFaultErrorDetail(WebError *e, const MessageDescription *d, u32 option, WebHeap *h, void *out, u32 size) {
    if (!e || !d || !out || option - 1 > 4) return WS_ARG;
    int optional = option == READ_OPTIONAL && size == sizeof(void *);
    const Element *x = d->element;
    Reader *r;
    int found = 0;
    if (optional) *(void **)out = NULL;
    // An empty action of the fault says nothing about its detail.
    if (!e->fault || !e->fault->detail || (d->action && d->action->length && e->action.length && !same(d->action, &e->action)))
        return optional ? 0 : fail(e, WS_FORMAT, "The fault has no such detail.");
    if (!x) return 0;
    TRY(WsCreateReader(NULL, 0, &r, e));
    u32 hr = WsSetInputToBuffer(r, e->fault->detail, NULL, 0, e);
    if (!failed(hr)) hr = WsReadToStartElement(r, NULL, NULL, NULL, e);
    if (!failed(hr)) hr = next(r, e);
    if (!failed(hr)) hr = WsReadToStartElement(r, x->local, x->ns, &found, e);
    if (!failed(hr) && found) hr = read_type(r, MAP_ELEMENT, x->type, x->description, option, h, out, size, e);
    else if (!failed(hr) && !optional) hr = fail(e, WS_FORMAT, "The fault has no such detail.");
    WsFreeReader(r);
    return hr;
}

// Channels
static u32 channel_property(Channel *c, const Property *p, WebError *e) {
    if (p->id >= COUNT(c->values) || !p->value) return bad_argument(e);
    switch (p->id) {
    case 40:  // proxy setting; 1 automatic, 2 none
        if (p->size == 4 && *(u32 *)p->value == 3) return fail(e, WS_UNSUPPORTED, "Custom proxies are not supported.");
        break;
    case 18:
        if (p->size == 4 && *(u32 *)p->value) return fail(e, WS_UNSUPPORTED, "Streamed messages are not supported.");
        break;
    case 24: case 25: case 26: case 36: case 37: case 41: case 44: return fail(e, WS_UNSUPPORTED, "The channel property is not supported.");
    case 42:  // Every added header is sent and every received one is available.
    case 47: case 48: return 0;
    }
    if (p->size != 4) return bad_argument(e);
    u32 v = *(u32 *)p->value;
    if (p->id == 4 && v != ENCODE_UTF8 && v != ENCODE_RAW) return fail(e, WS_UNSUPPORTED, "The encoding is not supported.");
    if ((p->id == 5 || p->id == 6) && v - 1 > 2) return bad_argument(e);
    c->values[p->id] = v;
    return 0;
}
void WIN(WsFreeChannel, 4) WsFreeChannel(Channel *c) {
    if (!c) return;
    if (c->request) WinHttpCloseHandle(c->request);
    if (c->connection) WinHttpCloseHandle(c->connection);
    if (c->session) WinHttpCloseHandle(c->session);
    WsFreeHeap(c->heap);
    give(c);
}
static u32 create_channel(u32 type, u32 binding, const Property *props, u32 count, const Security *security, int tls, Channel **out, WebError *e) {
    if (!out || (count && !props)) return bad_argument(e);
    *out = NULL;
    if (type != 8 || binding) return fail(e, WS_UNSUPPORTED, "Only HTTP requests are supported.");
    for (u32 j = 0; security && j < security->binding_count; ++j) {
        if (security->bindings[j]->type) return fail(e, WS_UNSUPPORTED, "Only transport security with TLS is supported.");
        for (u32 k = 0; k < security->bindings[j]->count; ++k) {
            u32 id = security->bindings[j]->properties[k].id;
            if (id == 1 || id == 20 || id == 23) return fail(e, WS_UNSUPPORTED, "The TLS property is not supported.");
        }
        tls = 1;
    }
    Channel *c = take(sizeof *c);
    if (!c) return no_memory(e);
    c->tls = tls;
    c->values[0] = 65536;
    c->values[4] = ENCODE_UTF8;
    c->values[5] = SOAP_1_2;
    c->values[6] = ADDRESSING_1_0;
    c->values[11] = 60000;
    c->values[12] = c->values[13] = c->values[14] = c->values[15] = 30000;
    c->values[34] = type;
    c->values[38] = tls ? 3 : 1;
    c->values[39] = 2;
    u32 hr = WsCreateHeap(1u << 20, 0, NULL, 0, &c->heap, e);
    for (u32 j = 0; !failed(hr) && j < count; ++j) hr = channel_property(c, props + j, e);
    if (failed(hr)) return WsFreeChannel(c), hr;
    if (c->values[5] == SOAP_NONE) c->values[6] = ADDRESSING_TRANSPORT;
    *out = c;
    return 0;
}
API(WsCreateChannel, 28) WsCreateChannel(u32 type, u32 binding, const Property *props, u32 count, const Security *security, Channel **out, WebError *e) {
    return create_channel(type, binding, props, count, security, 0, out, e);
}
API(WsGetChannelProperty, 20) WsGetChannelProperty(Channel *c, u32 id, void *out, u32 size, WebError *e) {
    if (!c || !out || id >= COUNT(c->values)) return bad_argument(e);
    if (id == 27) return size == sizeof(Wide) ? *(Wide *)out = c->url, 0 : bad_argument(e);
    if (size != 4) return bad_argument(e);
    *(u32 *)out = id == 8 ? c->state : c->values[id];
    return 0;
}
API(WsSetChannelProperty, 20) WsSetChannelProperty(Channel *c, u32 id, const void *in, u32 size, WebError *e) {
    Property p = {id, (void *)in, size};
    return c && in ? channel_property(c, &p, e) : bad_argument(e);
}
static u32 transport_error(Channel *c, WebError *e) {
    u32 code = GetLastError();
    if (c->aborted) return fail(e, ABORTED, "The operation was aborted.");
    if (e) e->original = 0x80070000 | code;
    switch (code) {
    case 12002: return fail(e, WS_TIMEOUT, "The endpoint did not answer in time.");
    case 12007: return fail(e, WS_NOT_FOUND, "The name of the endpoint is not known.");
    case 12029: return fail(e, WS_UNREACHABLE, "The endpoint cannot be reached.");
    case 12030: case 12152: return fail(e, WS_DISCONNECTED, "The connection to the endpoint was lost.");
    case 12175: return fail(e, WS_SECURITY, "The certificate of the endpoint is not trusted.");
    }
    return fail(e, WS_FAILURE, "The HTTP request failed.");
}
static int wide_prefix(const Wide *s, const char *text) {
    u32 j = 0;
    for (; text[j]; ++j)
        if (j >= s->length || (s->chars[j] | 32) != (u8)text[j]) return 0;
    return j;
}
// http[s]://host[:port][/path]
static u32 open_channel(Channel *c, const Wide *url, WebError *e) {
    u16 *host;
    if (c->state != CREATED) return fail(e, WS_OPERATION, "The channel was opened before.");
    if (!url->length || !url->chars || url->length > 65535) return bad_argument(e);
    u32 from = wide_prefix(url, "https://"), n = 0, port = 443;
    c->secure = from != 0;
    if (!from) from = wide_prefix(url, "http://"), port = 80;
    if (!from) return fail(e, WS_URL, "The URL of the endpoint is not valid.");
    if (c->tls != c->secure) return fail(e, WS_ARG, "The URL does not fit the security of the channel.");
    TRY(alloc(c->heap, ((size_t)url->length + 1) * 2, &c->url.chars, e));
    TRY(alloc(c->heap, ((size_t)url->length + 1) * 2, &host, e));
    TRY(alloc(c->heap, ((size_t)url->length + 2) * 2, &c->path, e));
    copy(c->url.chars, url->chars, (size_t)url->length * 2);
    c->url.length = url->length;
    c->url.chars[url->length] = 0;
    const u16 *p = c->url.chars + from;
    int bracket = 0;
    for (; *p && *p != '/' && *p != '?' && *p != '#' && (*p != ':' || bracket); ++p) {
        if (*p == '@') return fail(e, WS_URL, "The URL of the endpoint is not valid.");
        if (*p == '[' || *p == ']') bracket = *p == '[';
        host[n++] = *p;
    }
    host[n] = 0;
    if (*p == ':') {
        for (port = 0, ++p; *p - '0' < 10u && port < 65536; ++p) port = port * 10 + *p - '0';
        if (!port || port > 65535 || (*p && *p != '/' && *p != '?' && *p != '#')) return fail(e, WS_URL, "The URL of the endpoint is not valid.");
    }
    if (!n) return fail(e, WS_URL, "The URL of the endpoint is not valid.");
    n = 0;
    if (*p != '/') c->path[n++] = '/';
    while (*p && *p != '#') c->path[n++] = *p++;
    c->path[n] = 0;
    c->session = WinHttpOpen(L"MS-WebServices/1.0", 0, NULL, NULL, 0);
    if (!c->session || !WinHttpSetTimeouts(c->session, c->values[11], c->values[12], c->values[13], c->values[14]) ||
        !(c->connection = WinHttpConnect(c->session, host, port, 0))) return transport_error(c, e);
    c->state = CHANNEL_OPEN;
    return 0;
}
API(WsOpenChannel, 16) WsOpenChannel(Channel *c, const Endpoint *a, const Async *async, WebError *e) {
    return c && a ? open_channel(c, &a->url, e) : bad_argument(e);
}
API(WsCloseChannel, 12) WsCloseChannel(Channel *c, const Async *async, WebError *e) {
    if (!c) return bad_argument(e);
    if (c->state != CHANNEL_OPEN && c->state != CHANNEL_FAULTED) return fail(e, WS_OPERATION, "The channel is not open.");
    c->state = CHANNEL_CLOSED;
    return 0;
}
API(WsAbortChannel, 8) WsAbortChannel(Channel *c, WebError *e) {
    if (!c) return bad_argument(e);
    c->aborted = 1;
    if (c->state == CHANNEL_OPEN) c->state = CHANNEL_FAULTED;
    return 0;
}
API(WsResetChannel, 8) WsResetChannel(Channel *c, WebError *e) {
    if (!c) return bad_argument(e);
    if (c->state != CREATED && c->state != CHANNEL_CLOSED) return fail(e, WS_OPERATION, "The channel is not closed.");
    Handle *const handles[] = {&c->request, &c->connection, &c->session};
    for (u32 j = 0; j < COUNT(handles); ++j) {
        if (*handles[j]) WinHttpCloseHandle(*handles[j]);
        *handles[j] = 0;
    }
    WsResetHeap(c->heap, NULL);
    c->url = (Wide){0};
    c->state = CREATED;
    c->aborted = 0;
    return 0;
}
static u32 request_header(Handle request, WebHeap *h, const char *name, const Name *value, const char *end, WebError *e) {
    u8 *line;
    Wide text;
    u32 n = 0, k = 0;
    while (name[n]) ++n;
    while (end[k]) ++k;
    TRY(alloc(h, n + value->length + k + 1, &line, e));
    copy(line, name, n);
    copy(line + n, value->bytes, value->length);
    copy(line + n + value->length, end, k);
    for (u32 j = 0; j < value->length; ++j)
        if (value->bytes[j] < ' ' || value->bytes[j] == '"') return bad_argument(e);
    TRY(widen(h, line, n + value->length + k, &text, e));
    // Replace an earlier header of the same name.
    return WinHttpAddRequestHeaders(request, text.chars, text.length, 0xa0000000) ? 0 : fail(e, WS_ARG, "A header is not valid.");
}
static u32 send_message(Channel *c, Message *m, Handle *out, WebError *e) {
    static const u32 no_redirects = 2;
    Bytes body;
    *out = 0;
    TRY(end_envelope(m, e));
    TRY(WsGetWriterProperty(m->writer, 9, &body, sizeof body, e));
    Handle r = WinHttpOpenRequest(c->connection, L"POST", c->path, NULL, NULL, NULL, c->secure ? 0x800000 : 0);
    if (!r) return transport_error(c, e);
    u32 hr = 0;
    if (!c->values[43] && !WinHttpSetOption(r, 63, &no_redirects, 4)) hr = transport_error(c, e);
    if (!failed(hr)) hr = m->envelope == SOAP_1_2 && m->action.length
        ? request_header(r, m->heap, "Content-Type: application/soap+xml; charset=utf-8; action=\"", &m->action, "\"", e)
        : request_header(r, m->heap, m->raw ? "Content-Type: application/octet-stream" : m->envelope == SOAP_1_2
                             ? "Content-Type: application/soap+xml; charset=utf-8" : "Content-Type: text/xml; charset=utf-8", &empty_name, "", e);
    if (!failed(hr) && m->envelope == SOAP_1_1) hr = request_header(r, m->heap, "SOAPAction: \"", &m->action, "\"", e);
    for (Header *i = m->sent; i && !failed(hr); i = i->next) {
        u32 n = i->name.length;
        u16 *line;
        hr = alloc(m->heap, ((size_t)n + 2 + i->value.length) * 2, &line, e);
        if (failed(hr)) break;
        for (u32 j = 0; j < n; ++j) line[j] = i->name.bytes[j];
        copy(line + n, L": ", 4);
        copy(line + n + 2, i->value.chars, (size_t)i->value.length * 2);
        if (!WinHttpAddRequestHeaders(r, line, n + 2 + i->value.length, 0xa0000000)) hr = fail(e, WS_ARG, "A header is not valid.");
    }
    if (!failed(hr) && !WinHttpSendRequest(r, NULL, 0, body.bytes, body.length, body.length, 0)) hr = transport_error(c, e);
    m->state = MESSAGE_DONE;
    if (failed(hr)) WinHttpCloseHandle(r);
    else *out = r;
    return hr;
}
static u32 received_headers(Message *m, Handle r, WebError *e) {
    u32 size = 0, n = 0;
    u16 *text;
    Name all;
    WinHttpQueryHeaders(r, 22, NULL, NULL, &size, NULL);  // all lines, status first
    if (!size) return 0;
    TRY(alloc(m->heap, size + 2, &text, e));
    if (!WinHttpQueryHeaders(r, 22, NULL, text, &size, NULL)) return 0;
    TRY(narrow(m->heap, text, size / 2, &all, e));
    for (u32 j = 0; j < all.length; j = n + 1) {
        u32 colon = 0;
        for (n = j; n < all.length && all.bytes[n] != '\n'; ++n)
            if (all.bytes[n] == ':' && !colon) colon = n;
        if (!colon) continue;
        Name name = {colon - j, all.bytes + j, 0, 0}, value = trimmed((Name){n - colon - 1, all.bytes + colon + 1, 0, 0});
        TRY(add_header(m->heap, &m->received, &name, &value, e));
    }
    return 0;
}
static u32 receive_message(Channel *c, Message *m, Handle r, WebError *e) {
    u32 status = 0, size = 4, cap = 0, n = 0, got, limit = c->values[0];
    if (!WinHttpReceiveResponse(r, NULL) || !WinHttpQueryHeaders(r, 0x20000013, NULL, &status, &size, NULL)) return transport_error(c, e);
    TRY(received_headers(m, r, e));
    do {
        if (!grow((void **)&m->data, &cap, n + 8192, 1)) return no_memory(e);
        if (!WinHttpReadData(r, m->data + n, cap - n, &got)) return transport_error(c, e);
        n += got;
        if (n > limit) return fail(e, WS_QUOTA, "The answer is larger than the channel allows.");
    } while (got);
    if (c->aborted) return fail(e, ABORTED, "The operation was aborted.");
    if (status / 100 != 2 && !(status == 500 && n && m->envelope != SOAP_NONE)) {
        char text[64];
        _snprintf(text, sizeof text, "The endpoint answered with HTTP status %u.", status);
        if (e) e->original = 0x80190000 | status;
        u32 hr = status == 401 || status == 403 ? WS_ACCESS : status == 404 || status == 410 ? WS_NOT_FOUND : status == 407 ? WS_PROXY_AUTH :
                 status == 408 || status == 504 ? WS_TIMEOUT : status == 503 ? WS_BUSY : status == 502 ? WS_NOT_AVAILABLE : WS_FAILURE;
        return fail(e, hr, text);
    }
    return open_envelope(m, m->data, n, e);
}
static u32 usable_channel(Channel *c, WebError *e) {
    if (c->aborted) return fail(e, ABORTED, "The channel was aborted.");
    return c->state == CHANNEL_OPEN ? 0 : fail(e, WS_OPERATION, "The channel is not open.");
}
API(WsWriteMessageStart, 16) WsWriteMessageStart(Channel *c, Message *m, const Async *async, WebError *e) {
    if (!c || !m) return bad_argument(e);
    TRY(usable_channel(c, e));
    if (m->state != MESSAGE_INITIALIZED || c->request) return fail(e, WS_OPERATION, "The message cannot be written now.");
    if (!m->to.length) TRY(narrow(m->heap, c->url.chars, c->url.length, &m->to, e));
    return start_envelope(m, e);
}
API(WsWriteMessageEnd, 16) WsWriteMessageEnd(Channel *c, Message *m, const Async *async, WebError *e) {
    if (!c || !m) return bad_argument(e);
    TRY(usable_channel(c, e));
    if (m->state != MESSAGE_WRITING) return fail(e, WS_OPERATION, "The message is not being written.");
    return send_message(c, m, &c->request, e);
}
API(WsReadMessageStart, 16) WsReadMessageStart(Channel *c, Message *m, const Async *async, WebError *e) {
    if (!c || !m) return bad_argument(e);
    TRY(usable_channel(c, e));
    if (!c->request || m->state != MESSAGE_EMPTY) return fail(e, WS_OPERATION, "There is no answer to read.");
    u32 hr = receive_message(c, m, c->request, e);
    WinHttpCloseHandle(c->request);
    c->request = 0;
    return hr;
}
API(WsReadMessageEnd, 16) WsReadMessageEnd(Channel *c, Message *m, const Async *async, WebError *e) {
    if (!c || !m) return bad_argument(e);
    if (m->state != MESSAGE_READING) return fail(e, WS_OPERATION, "The message is not being read.");
    m->state = MESSAGE_DONE;
    return 0;
}
API(WsAbandonMessage, 12) WsAbandonMessage(Channel *c, Message *m, WebError *e) {
    if (!c || !m) return bad_argument(e);
    if (m->state != MESSAGE_READING && m->state != MESSAGE_WRITING) return fail(e, WS_OPERATION, "The message is not in use.");
    m->state = MESSAGE_DONE;
    return 0;
}

// Service proxies
static u32 create_proxy(u32 type, u32 binding, const Security *security, int tls, const Property *proxy, u32 proxy_count,
                        const Property *channel, u32 channel_count, Proxy **out, WebError *e) {
    if (!out || (proxy_count && !proxy)) return bad_argument(e);
    *out = NULL;
    Proxy *p = take(sizeof *p);
    if (!p) return no_memory(e);
    p->timeout = 30000;
    u32 hr = create_channel(type, binding, channel, channel_count, security, tls, &p->channel, e);
    for (u32 j = 0; !failed(hr) && j < proxy_count; ++j) {
        if (proxy[j].id == 0 && proxy[j].size == 4 && proxy[j].value) p->timeout = *(u32 *)proxy[j].value;
        else if (proxy[j].id > 6 || proxy[j].id == 3) hr = bad_argument(e);
    }
    if (failed(hr)) {
        WsFreeChannel(p->channel);
        give(p);
        return hr;
    }
    *out = p;
    return 0;
}
API(WsCreateServiceProxy, 36) WsCreateServiceProxy(u32 type, u32 binding, const Security *security, const Property *proxy, u32 proxy_count, const Property *channel,
                         u32 channel_count, Proxy **out, WebError *e) {
    return create_proxy(type, binding, security, 0, proxy, proxy_count, channel, channel_count, out, e);
}
// A template brings the values of the program, its description the ones of the policy.
API(WsCreateServiceProxyFromTemplate, 40) WsCreateServiceProxyFromTemplate(u32 type, const Property *proxy, u32 proxy_count, u32 template, const void *value, u32 value_size,
                                     const void *description, u32 description_size, Proxy **out, WebError *e) {
    typedef struct { Property *list; u32 count; } List;
    struct { List channel, security, tls; void *certificate; } mine = {{0}};
    struct { List channel, security, tls; } policy = {{0}};
    Property all[64];
    u32 n = 0;
    if (!description || (value_size && !value)) return bad_argument(e);
    if (template > 1) return fail(e, WS_UNSUPPORTED, "The binding is not supported.");
    if (value_size > sizeof mine || description_size > sizeof policy) return bad_argument(e);
    copy(&mine, value, value_size);
    copy(&policy, description, description_size);
    if (mine.certificate) return fail(e, WS_UNSUPPORTED, "Client certificates are not supported.");
    if (policy.channel.count > COUNT(all) || mine.channel.count > COUNT(all) - policy.channel.count) return bad_argument(e);
    copy(all, policy.channel.list, policy.channel.count * sizeof *all);
    n = policy.channel.count;
    copy(all + n, mine.channel.list, mine.channel.count * sizeof *all);
    n += mine.channel.count;
    SecurityBinding tls = {0, mine.tls.list, mine.tls.count}, *bindings[] = {&tls};
    Security security = {bindings, 1, 0, 0};
    return create_proxy(type, 0, template == 1 ? &security : NULL, 0, proxy, proxy_count, all, n, out, e);
}
API(WsOpenServiceProxy, 16) WsOpenServiceProxy(Proxy *p, const Endpoint *a, const Async *async, WebError *e) {
    if (!p || !a) return bad_argument(e);
    TRY(open_channel(p->channel, &a->url, e));
    p->state = PROXY_OPEN;
    return 0;
}
API(WsCloseServiceProxy, 12) WsCloseServiceProxy(Proxy *p, const Async *async, WebError *e) {
    if (!p) return bad_argument(e);
    if (p->state != PROXY_OPEN && p->state != PROXY_FAULTED) return fail(e, WS_OPERATION, "The service proxy is not open.");
    p->channel->state = CHANNEL_CLOSED;
    p->state = PROXY_CLOSED;
    return 0;
}
API(WsAbortServiceProxy, 8) WsAbortServiceProxy(Proxy *p, WebError *e) {
    if (!p) return bad_argument(e);
    p->channel->aborted = 1;
    if (p->state == PROXY_OPEN) p->state = PROXY_FAULTED;
    return 0;
}
API(WsResetServiceProxy, 8) WsResetServiceProxy(Proxy *p, WebError *e) {
    if (!p) return bad_argument(e);
    TRY(WsResetChannel(p->channel, e));
    p->state = CREATED;
    return 0;
}
void WIN(WsFreeServiceProxy, 4) WsFreeServiceProxy(Proxy *p) {
    if (!p) return;
    WsFreeChannel(p->channel);
    give(p);
}
API(WsGetServiceProxyProperty, 20) WsGetServiceProxyProperty(Proxy *p, u32 id, void *out, u32 size, WebError *e) {
    if (!p || !out || size != 4 || (id != 0 && id != 3)) return bad_argument(e);
    *(u32 *)out = id ? p->state : p->timeout;
    return 0;
}

// Arguments: a pointer to the value for input, a pointer to the address of
// the caller's variable for output and for both directions.
static u32 argument(const Struct *s, const Parameter *p, u32 index, u8 *base, void *variable, int store, WebError *e) {
    if (index >= s->count || !variable) return bad_argument(e);
    const Field *f = s->fields[index];
    u32 offset = f->offset, size = f->mapping == F_REPEATING || p->type == 1 ? sizeof(void *) : field_size(f, f->options);
    if (p->type == 2) offset = f->count_offset, size = 4;
    if (p->type > 2 || !size || offset > s->size || size > s->size - offset) return bad_argument(e);
    if (store) copy(variable, base + offset, size);
    else copy(base + offset, variable, size);
    return 0;
}
typedef u32 (*MessageProc)(Message *, WebHeap *, void *, WebError *);
typedef struct { MessageProc call; void *state; } MessageCallback;
static u32 call(Proxy *p, const Operation *o, void *const *arguments, WebHeap *h, const MessageCallback *before, const MessageCallback *after,
                Message *in, Message *out, WebError *e) {
    const Element *send = o->input->element, *receive = o->output ? o->output->element : NULL;
    const Struct *to = send ? send->description : NULL, *from = receive ? receive->description : NULL;
    void *body = NULL, *answer = NULL;
    Handle request;
    if ((send && send->type != T_STRUCT) || (receive && receive->type != T_STRUCT)) return bad_argument(e);
    if (to) {
        TRY(alloc(in->heap, to->size, &body, e));
        clear(body, to->size);
        for (u32 j = 0; j < o->count; ++j) {
            const Parameter *a = o->parameters + j;
            if (a->type == 3) {
                if (a->input != 0xffff) body = *(void *const *)arguments[j];
            } else if (a->input != 0xffff)
                TRY(argument(to, a, a->input, body, a->output != 0xffff ? *(void **)arguments[j] : arguments[j], 0, e));
        }
    }
    TRY(WsInitializeMessage(in, 2, NULL, e));
    TRY(copy_name(in->heap, o->input->action, &in->action, e));
    TRY(narrow(in->heap, p->channel->url.chars, p->channel->url.length, &in->to, e));
    if (before) TRY(before->call(in, in->heap, before->state, e));
    TRY(start_envelope(in, e));
    if (send) TRY(WsWriteElement(in->writer, send, WRITE_POINTER, &body, sizeof body, e));
    TRY(send_message(p->channel, in, &request, e));
    u32 hr = o->output ? receive_message(p->channel, out, request, e) : WinHttpReceiveResponse(request, NULL) ? 0 : transport_error(p->channel, e);
    WinHttpCloseHandle(request);
    if (failed(hr) || !o->output) return hr;
    if (after) TRY(after->call(out, h, after->state, e));
    if (out->fault) return receive_fault(out, e);
    if (!receive) return 0;
    TRY(WsReadElement(out->reader, receive, READ_POINTER, h, &answer, sizeof answer, e));
    for (u32 j = 0; j < o->count; ++j) {
        const Parameter *a = o->parameters + j;
        void *variable = a->output != 0xffff ? *(void **)arguments[j] : NULL;
        if (!variable) continue;
        if (a->type == 3) *(void **)variable = answer;
        else TRY(argument(from, a, a->output, answer, variable, 1, e));
    }
    return 0;
}
API(WsCall, 32) WsCall(Proxy *p, const Operation *o, void *const *arguments, WebHeap *h, const Property *props, u32 count, const Async *async, WebError *e) {
    if (!p || !o || !o->input || (o->count && (!arguments || !o->parameters)) || (count && !props)) return bad_argument(e);
    const MessageCallback *before = NULL, *after = NULL;
    for (u32 j = 0; j < count; ++j) {
        if (props[j].id > 3 || !props[j].value) return bad_argument(e);
        if (props[j].id == 1) before = props[j].value;
        if (props[j].id == 2) after = props[j].value;
    }
    TRY(usable_channel(p->channel, e));
    Message *in = NULL, *out = NULL;
    u32 hr = WsCreateMessageForChannel(p->channel, NULL, 0, &in, e);
    if (!failed(hr)) hr = WsCreateMessageForChannel(p->channel, NULL, 0, &out, e);
    if (!failed(hr)) hr = call(p, o, arguments, h, before, after, in, out, e);
    WsFreeMessage(in);
    WsFreeMessage(out);
    return hr;
}
typedef u32 (*PullProc)(void *, void *, u32, u32 *, const Async *, WebError *);
API(WsPullBytes, 16) WsPullBytes(Writer *w, PullProc pull, void *state, WebError *e) {
    u8 piece[1024];
    u32 n;
    if (!w || !pull) return bad_argument(e);
    do {
        n = 0;
        TRY(pull(state, piece, sizeof piece, &n, NULL, e));
        if (n > sizeof piece) return bad_argument(e);
        TRY(WsWriteBytes(w, piece, n, e));
    } while (n);
    return 0;
}
