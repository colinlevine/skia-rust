/*
 * Safe Rust bridge for:
 *   src/xml/SkXMLParser.cpp
 *   src/xml/SkDOM.cpp
 *   src/xml/SkXMLWriter.cpp
 * (Phase 5.5 thinned bridge; direct third_party/expat C ABI invoked from Rust).
 */

#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/private/SkTArray.h"
#include "src/rust_bridge/gen/skia_rs_xml_json.h"
#include "src/xml/SkDOM.h"
#include "src/xml/SkXMLParser.h"
#include "src/xml/SkXMLWriter.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string_view>

struct SkDOMAttr { const char* fName; const char* fValue; };
struct SkDOMNode { const SkiaRsXmlDom* fDom; uint32_t fIndex; };
static_assert(sizeof(SkDOMAttr) == sizeof(SkiaRsDomAttr));
static_assert(sizeof(SkDOMNode) == sizeof(SkiaRsDomNode));

namespace {

inline const SkiaRsDomNode* to_rs(const SkDOMNode* n) { return reinterpret_cast<const SkiaRsDomNode*>(n); }
inline const SkDOMNode* from_rs(const SkiaRsDomNode* n) { return reinterpret_cast<const SkDOMNode*>(n); }
inline const SkiaRsDomAttr* to_rs(const SkDOMAttr* a) { return reinterpret_cast<const SkiaRsDomAttr*>(a); }
inline const SkDOMAttr* from_rs(const SkiaRsDomAttr* a) { return reinterpret_cast<const SkDOMAttr*>(a); }
inline const uint8_t* u8_ptr(const char* s) { return reinterpret_cast<const uint8_t*>(s); }

struct OwnedBytes {
    SkiaRsXmlJsonBytes buf{nullptr, 0, 0};
    ~OwnedBytes() { skia_rs_xml_json_free_bytes(buf); }
    const char* c_str() const { return reinterpret_cast<const char*>(buf.ptr); }
    void writeTo(SkWStream& s) const { s.write(buf.ptr, buf.len); }
};

struct DomHolder {
    SkiaRsXmlDom* fDom;
    explicit DomHolder(SkiaRsXmlDom* dom) : fDom(dom) {}
    ~DomHolder() { skia_rs_xml_dom_destroy(fDom); }
};

size_t stream_read_cb(void* ctx, uint8_t* buf, size_t max_len, bool* out_eof) {
    auto* stream = static_cast<SkStream*>(ctx);
    size_t n = stream->read(buf, max_len);
    *out_eof = stream->isAtEnd();
    return n;
}

struct StreamInput {
    const uint8_t* mem = nullptr;
    size_t len = 0;
    SkiaRsXmlStreamReadFn read_cb = nullptr;
    void* read_ctx = nullptr;
    explicit StreamInput(SkStream& s) {
        if (s.getMemoryBase() && s.hasLength()) {
            const size_t pos = s.getPosition();
            mem = static_cast<const uint8_t*>(s.getMemoryBase()) + pos;
            len = s.getLength() - pos;
        } else {
            read_cb = stream_read_cb;
            read_ctx = &s;
        }
    }
};

}  // namespace

// ============================================================================
// SkXMLParserError & SkXMLParser
// ============================================================================

SkXMLParserError::SkXMLParserError() : fCode(kNoError), fLineNumber(-1), fNativeCode(-1) { this->reset(); }
SkXMLParserError::~SkXMLParserError() = default;
void SkXMLParserError::reset() { fCode = kNoError; fLineNumber = -1; fNativeCode = -1; }

void SkXMLParserError::getErrorString(SkString* str) const {
    SkASSERT(str);
    if (fCode != kNoError) {
        OwnedBytes out;
        skia_rs_xml_error_format(static_cast<int32_t>(fCode), u8_ptr(fNoun.c_str()), fNoun.size(), &out.buf);
        if (out.buf.len > 0) { str->append(out.c_str(), out.buf.len); }
    } else {
        SkString temp;
        SkXMLParser::GetNativeErrorString(fNativeCode, &temp);
        str->append(temp);
    }
}

struct SkXMLParser::ParsingContext {
    static void onStart(void* ctx, const uint8_t* name, size_t nameLen,
                        const SkiaRsXmlAttrSlice* rawAttrs, size_t count) {
        skia_private::STArray<16, Attribute> attrs;
        for (size_t i = 0; i < count; ++i) {
            attrs.push_back({
                    std::string_view(reinterpret_cast<const char*>(rawAttrs[i].name), rawAttrs[i].name_len),
                    std::string_view(reinterpret_cast<const char*>(rawAttrs[i].value), rawAttrs[i].value_len),
            });
        }
        static_cast<SkXMLParser*>(ctx)->onStartElement(
                std::string_view(reinterpret_cast<const char*>(name), nameLen), attrs);
    }
    static void onEnd(void* ctx, const uint8_t* name, size_t nameLen) {
        static_cast<SkXMLParser*>(ctx)->onEndElement(
                std::string_view(reinterpret_cast<const char*>(name), nameLen));
    }
    static void onText(void* ctx, const uint8_t* text, size_t len) {
        static_cast<SkXMLParser*>(ctx)->onText(
                std::string_view(reinterpret_cast<const char*>(text), len));
    }
};

SkXMLParser::SkXMLParser(SkXMLParserError* parserError) : fError(parserError) {}
SkXMLParser::~SkXMLParser() = default;
bool SkXMLParser::parse(SkStream& docStream) {
    StreamInput in(docStream);
    SkiaRsXmlParseCallbacks cbs{this, ParsingContext::onStart, ParsingContext::onEnd, ParsingContext::onText};
    return skia_rs_xml_parse(in.mem, in.len, in.read_cb, in.read_ctx, &cbs);
}
bool SkXMLParser::parse(const char doc[], size_t len) { SkMemoryStream s(doc, len); return this->parse(s); }
void SkXMLParser::GetNativeErrorString(int, SkString*) {}
void SkXMLParser::onStartElement(std::string_view, SkSpan<const Attribute>) {}
void SkXMLParser::onEndElement(std::string_view) {}
void SkXMLParser::onText(std::string_view) {}

// ============================================================================
// SkDOM
// ============================================================================

SkDOM::SkDOM() : fAlloc(4096), fRoot(nullptr) {}
SkDOM::~SkDOM() { fRoot = nullptr; }
const SkDOM::Node* SkDOM::getRootNode() const { return fRoot; }

const SkDOM::Node* SkDOM::getFirstChild(const Node* n, const char elem[]) const { SkASSERT(n); return from_rs(skia_rs_xml_dom_first_child(to_rs(n), elem)); }
const SkDOM::Node* SkDOM::getNextSibling(const Node* n, const char elem[]) const { SkASSERT(n); return from_rs(skia_rs_xml_dom_next_sibling(to_rs(n), elem)); }
SkDOM::Type SkDOM::getType(const Node* n) const { SkASSERT(n); return static_cast<Type>(skia_rs_xml_dom_node_type(to_rs(n))); }
const char* SkDOM::getName(const Node* n) const { SkASSERT(n); return skia_rs_xml_dom_node_name(to_rs(n)); }
const char* SkDOM::findAttr(const Node* n, const char name[]) const { SkASSERT(n); return skia_rs_xml_dom_find_attr(to_rs(n), name); }
const SkDOM::Attr* SkDOM::getFirstAttr(const Node* n) const { SkASSERT(n); return from_rs(skia_rs_xml_dom_first_attr(to_rs(n))); }
const SkDOM::Attr* SkDOM::getNextAttr(const Node* n, const Attr* a) const { SkASSERT(n); return from_rs(skia_rs_xml_dom_next_attr(to_rs(n), to_rs(a))); }
const char* SkDOM::getAttrName(const Node* n, const Attr* a) const { SkASSERT(n && a); return a->fName; }
const char* SkDOM::getAttrValue(const Node* n, const Attr* a) const { SkASSERT(n && a); return a->fValue; }

SkDOM::AttrIter::AttrIter(const SkDOM&, const SkDOM::Node* node) {
    SkASSERT(node);
    const SkiaRsDomAttr *begin = nullptr, *end = nullptr;
    skia_rs_xml_dom_attr_range(to_rs(node), &begin, &end);
    fAttr = from_rs(begin);
    fStop = from_rs(end);
}
const char* SkDOM::AttrIter::next(const char** value) {
    if (fAttr >= fStop) { return nullptr; }
    const char* name = fAttr->fName;
    if (value) { *value = fAttr->fValue; }
    fAttr += 1;
    return name;
}

const SkDOM::Node* SkDOM::build(SkStream& docStream, int* errorOnLineNumber) {
    fRoot = nullptr;
    fAlloc.reset();
    StreamInput in(docStream);
    SkiaRsXmlDom* dom = skia_rs_xml_dom_build(in.mem, in.len, in.read_cb, in.read_ctx);
    if (errorOnLineNumber) { *errorOnLineNumber = -1; }
    if (!dom) { return nullptr; }
    fAlloc.make<DomHolder>(dom);
    fRoot = const_cast<Node*>(from_rs(skia_rs_xml_dom_get_root(dom)));
    return fRoot;
}

int  SkDOM::countChildren(const Node* n, const char elem[]) const { SkASSERT(n); return skia_rs_xml_dom_count_children(to_rs(n), elem); }
bool SkDOM::findS32(const Node* n, const char name[], int32_t* v) const { SkASSERT(n); return skia_rs_xml_dom_find_s32(to_rs(n), name, v); }
bool SkDOM::findScalars(const Node* n, const char name[], SkScalar v[], int c) const { SkASSERT(n); return skia_rs_xml_dom_find_scalars(to_rs(n), name, v, c); }
bool SkDOM::findHex(const Node* n, const char name[], uint32_t* v) const { SkASSERT(n); return skia_rs_xml_dom_find_hex(to_rs(n), name, v); }
bool SkDOM::findBool(const Node* n, const char name[], bool* v) const { SkASSERT(n); return skia_rs_xml_dom_find_bool(to_rs(n), name, v); }
int  SkDOM::findList(const Node* n, const char name[], const char list[]) const { SkASSERT(n); return skia_rs_xml_dom_find_list(to_rs(n), name, list); }
bool SkDOM::hasAttr(const Node* n, const char name[], const char v[]) const { SkASSERT(n); return skia_rs_xml_dom_has_attr(to_rs(n), name, v); }
bool SkDOM::hasS32(const Node* n, const char name[], int32_t v) const { SkASSERT(n); return skia_rs_xml_dom_has_s32(to_rs(n), name, v); }
bool SkDOM::hasScalar(const Node* n, const char name[], SkScalar v) const { SkASSERT(n); return skia_rs_xml_dom_has_scalar(to_rs(n), name, v); }
bool SkDOM::hasHex(const Node* n, const char name[], uint32_t v) const { SkASSERT(n); return skia_rs_xml_dom_has_hex(to_rs(n), name, v); }
bool SkDOM::hasBool(const Node* n, const char name[], bool v) const { SkASSERT(n); return skia_rs_xml_dom_has_bool(to_rs(n), name, v); }

// ============================================================================
// SkXMLWriter & SkXMLStreamWriter
// ============================================================================

SkXMLWriter::SkXMLWriter(bool doEscapeMarkup) : fDoEscapeMarkup(doEscapeMarkup) {}
SkXMLWriter::~SkXMLWriter() { SkASSERT(fElems.empty()); }
void SkXMLWriter::flush() { while (!fElems.empty()) { this->endElement(); } }
void SkXMLWriter::addAttribute(const char name[], const char value[]) { this->addAttributeLen(name, value, strlen(value)); }
void SkXMLWriter::addS32Attribute(const char name[], int32_t v) {
    char buf[32];
    size_t len = skia_rs_xml_writer_format_s32_buf(v, reinterpret_cast<uint8_t*>(buf), sizeof(buf) - 1);
    buf[len] = '\0';
    this->onAddAttributeLen(name, buf, len);
}
void SkXMLWriter::addHexAttribute(const char name[], uint32_t v, int minD) {
    char buf[16];
    size_t len = skia_rs_xml_writer_format_hex_buf(v, minD, reinterpret_cast<uint8_t*>(buf), sizeof(buf) - 1);
    buf[len] = '\0';
    this->onAddAttributeLen(name, buf, len);
}
void SkXMLWriter::addScalarAttribute(const char name[], SkScalar v) {
    char buf[64];
    size_t len = skia_rs_xml_writer_format_scalar_buf(v, reinterpret_cast<uint8_t*>(buf), sizeof(buf) - 1);
    buf[len] = '\0';
    this->onAddAttributeLen(name, buf, len);
}
void SkXMLWriter::addText(const char text[], size_t len) {
    if (!fElems.empty()) { this->onAddText(text, len); fElems.back()->fHasText = true; }
}
void SkXMLWriter::doEnd(Elem* elem) { delete elem; }
bool SkXMLWriter::doStart(const char name[], size_t len) {
    int level = fElems.size();
    bool first = level > 0 && !fElems[level - 1]->fHasChildren;
    if (first) { fElems[level - 1]->fHasChildren = true; }
    *fElems.append() = new Elem(name, len);
    return first;
}
SkXMLWriter::Elem* SkXMLWriter::getEnd() { Elem* e = fElems.back(); fElems.pop_back(); return e; }
const char* SkXMLWriter::getHeader() { return skia_rs_xml_writer_header(); }
void SkXMLWriter::startElement(const char name[]) { this->startElementLen(name, strlen(name)); }
void SkXMLWriter::startElementLen(const char elem[], size_t len) { this->onStartElementLen(elem, len); }
void SkXMLWriter::writeHeader() {}
void SkXMLWriter::addAttributeLen(const char name[], const char value[], size_t len) {
    if (fDoEscapeMarkup) {
        char stackBuf[256];
        size_t outLen = 0;
        OwnedBytes heapEsc;
        if (skia_rs_xml_writer_escape_markup_buf(
                    u8_ptr(value), len, reinterpret_cast<uint8_t*>(stackBuf),
                    sizeof(stackBuf) - 1, &outLen, &heapEsc.buf)) {
            if (heapEsc.buf.ptr) {
                this->onAddAttributeLen(name, heapEsc.c_str(), heapEsc.buf.len);
            } else {
                stackBuf[outLen] = '\0';
                this->onAddAttributeLen(name, stackBuf, outLen);
            }
            return;
        }
    }
    this->onAddAttributeLen(name, value, len);
}

static void write_dom(const SkDOM& dom, const SkDOM::Node* node, SkXMLWriter* w, bool skipRoot) {
    if (!skipRoot) {
        const char* elem = dom.getName(node);
        if (dom.getType(node) == SkDOM::kText_Type) {
            SkASSERT(dom.countChildren(node) == 0);
            w->addText(elem, strlen(elem));
            return;
        }
        w->startElement(elem);
        SkDOM::AttrIter iter(dom, node);
        const char *name, *value;
        while ((name = iter.next(&value)) != nullptr) { w->addAttribute(name, value); }
    }
    for (node = dom.getFirstChild(node, nullptr); node; node = dom.getNextSibling(node, nullptr)) {
        write_dom(dom, node, w, false);
    }
    if (!skipRoot) { w->endElement(); }
}
void SkXMLWriter::writeDOM(const SkDOM& dom, const SkDOM::Node* node, bool skipRoot) {
    if (node) { write_dom(dom, node, this, skipRoot); }
}

SkXMLStreamWriter::SkXMLStreamWriter(SkWStream* stream, uint32_t flags) : fStream(*stream), fFlags(flags) {}
SkXMLStreamWriter::~SkXMLStreamWriter() { this->flush(); }

void SkXMLStreamWriter::onAddAttributeLen(const char name[], const char value[], size_t len) {
    SkASSERT(!fElems.back()->fHasChildren && !fElems.back()->fHasText);
    const size_t nameLen = strlen(name);
    uint8_t stackBuf[256];
    size_t n = skia_rs_xml_writer_format_attr_buf(
            u8_ptr(name), nameLen, u8_ptr(value), len, stackBuf, sizeof(stackBuf));
    if (n > 0) {
        fStream->write(stackBuf, n);
        return;
    }
    // Zero-copy streaming path for large attributes (e.g. long SVG `d` paths or base64 URIs).
    if (nameLen + 3 <= sizeof(stackBuf)) {
        stackBuf[0] = ' ';
        memcpy(stackBuf + 1, name, nameLen);
        stackBuf[1 + nameLen] = '=';
        stackBuf[2 + nameLen] = '"';
        fStream->write(stackBuf, nameLen + 3);
    } else {
        fStream->write(" ", 1);
        fStream->write(name, nameLen);
        fStream->write("=\"", 2);
    }
    fStream->write(value, len);
    fStream->write("\"", 1);
}
void SkXMLStreamWriter::onAddText(const char text[], size_t len) {
    Elem* e = fElems.back();
    const bool needsClose = !e->fHasChildren && !e->fHasText;
    const size_t depth = static_cast<size_t>(fElems.size());
    uint8_t stackBuf[256];
    size_t n = skia_rs_xml_writer_format_text_buf(
            u8_ptr(text), len, depth, needsClose, fFlags, stackBuf, sizeof(stackBuf));
    if (n > 0) {
        fStream->write(stackBuf, n);
        return;
    }
    OwnedBytes c;
    skia_rs_xml_writer_format_text(u8_ptr(text), len, depth, needsClose, fFlags, &c.buf);
    c.writeTo(*fStream);
}
void SkXMLStreamWriter::onEndElement() {
    Elem* e = this->getEnd();
    const size_t remDepth = static_cast<size_t>(fElems.size());
    const bool hasBody = e->fHasChildren || e->fHasText;
    uint8_t stackBuf[256];
    size_t n = skia_rs_xml_writer_format_end_elem_buf(
            u8_ptr(e->fName.c_str()), e->fName.size(), remDepth, hasBody, fFlags,
            stackBuf, sizeof(stackBuf));
    if (n > 0) {
        fStream->write(stackBuf, n);
    } else {
        OwnedBytes c;
        skia_rs_xml_writer_format_end_elem(
                u8_ptr(e->fName.c_str()), e->fName.size(), remDepth, hasBody, fFlags, &c.buf);
        c.writeTo(*fStream);
    }
    this->doEnd(e);
}
void SkXMLStreamWriter::onStartElementLen(const char name[], size_t len) {
    size_t lvl = static_cast<size_t>(fElems.size());
    bool first = this->doStart(name, len);
    uint8_t stackBuf[256];
    size_t n = skia_rs_xml_writer_format_start_elem_buf(
            u8_ptr(name), len, lvl, first, fFlags, stackBuf, sizeof(stackBuf));
    if (n > 0) {
        fStream->write(stackBuf, n);
        return;
    }
    OwnedBytes c;
    skia_rs_xml_writer_format_start_elem(u8_ptr(name), len, lvl, first, fFlags, &c.buf);
    c.writeTo(*fStream);
}
void SkXMLStreamWriter::writeHeader() {
    uint8_t stackBuf[64];
    size_t n = skia_rs_xml_writer_format_header_buf(fFlags, stackBuf, sizeof(stackBuf));
    if (n > 0) {
        fStream->write(stackBuf, n);
        return;
    }
    OwnedBytes c;
    skia_rs_xml_writer_format_header(fFlags, &c.buf);
    c.writeTo(*fStream);
}
void SkXMLStreamWriter::newline() { if (!(fFlags & kNoPretty_Flag)) { fStream->newline(); } }
void SkXMLStreamWriter::tab(int level) {
    if (!(fFlags & kNoPretty_Flag)) { for (int i = 0; i < level; i++) { fStream->writeText("\t"); } }
}
