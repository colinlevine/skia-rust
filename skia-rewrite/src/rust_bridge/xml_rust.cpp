/*
 * Safe Rust bridge for:
 *   src/xml/SkXMLParser.cpp
 *   src/xml/SkDOM.cpp
 *   src/xml/SkXMLWriter.cpp
 * (Phase 5.3 skia-rs-xml-json, optional("xml")).
 *
 * Low-level XML tokenization continues to call third_party/expat directly across
 * this boundary, while parser state/buffering/error formatting/hash-salt, DOM
 * construction/storage/traversal/attribute parsing, and XML writer escaping &
 * formatting live in safe Rust (`skia-rs-xml-json`).
 */

#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkTime.h"
#include "src/core/SkUtils.h"
#include "src/xml/SkDOM.h"
#include "src/xml/SkXMLParser.h"
#include "src/xml/SkXMLWriter.h"

#include <expat.h>

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string_view>

// XML_SetHashSalt16Bytes() was added in Expat 2.8.0.
#if XML_MAJOR_VERSION > 2 || (XML_MAJOR_VERSION == 2 && XML_MINOR_VERSION >= 8)
#define SK_EXPAT_HAS_HASH_SALT_16_BYTES
#endif

// XML_GetCurrentLineNumber64() and XML_GetCurrentColumnNumber64() were added in Expat 2.9.0.
[[maybe_unused]] static uint64_t sk_xml_current_line(XML_Parser parser) {
#if XML_MAJOR_VERSION > 2 || (XML_MAJOR_VERSION == 2 && XML_MINOR_VERSION >= 9)
    return XML_GetCurrentLineNumber64(parser);
#else
    return XML_GetCurrentLineNumber(parser);
#endif
}

[[maybe_unused]] static uint64_t sk_xml_current_column(XML_Parser parser) {
#if XML_MAJOR_VERSION > 2 || (XML_MAJOR_VERSION == 2 && XML_MINOR_VERSION >= 9)
    return XML_GetCurrentColumnNumber64(parser);
#else
    return XML_GetCurrentColumnNumber(parser);
#endif
}

struct SkiaRsXmlParserState;
struct SkiaRsXmlDomBuilder;
struct SkiaRsXmlDom;

struct SkDOMAttr {
    const char* fName;
    const char* fValue;
};

struct SkDOMNode {
    const SkiaRsXmlDom* fDom;
    uint32_t fIndex;
};

namespace {

struct SkiaRsXmlJsonBytes {
    uint8_t* ptr;
    size_t len;
    size_t cap;
};

extern "C" {

void skia_rs_xml_json_free_bytes(SkiaRsXmlJsonBytes buf);

// SkXMLParser / SkXMLParserError
void skia_rs_xml_error_format(int32_t code,
                              const uint8_t* noun,
                              size_t noun_len,
                              SkiaRsXmlJsonBytes* out);
void skia_rs_xml_hash_salt_16(uint64_t time_bits, uint8_t* out16);
uint32_t skia_rs_xml_hash_salt_u32(uint64_t time_bits);

SkiaRsXmlParserState* skia_rs_xml_parser_state_new();
void skia_rs_xml_parser_state_destroy(SkiaRsXmlParserState* state);
void skia_rs_xml_parser_state_append_text(SkiaRsXmlParserState* state,
                                          const uint8_t* data,
                                          size_t len);
bool skia_rs_xml_parser_state_has_text(const SkiaRsXmlParserState* state);
const uint8_t* skia_rs_xml_parser_state_text_ptr(const SkiaRsXmlParserState* state,
                                                 size_t* out_len);
void skia_rs_xml_parser_state_clear_text(SkiaRsXmlParserState* state);
bool skia_rs_xml_parser_state_on_entity_decl(SkiaRsXmlParserState* state);
void skia_rs_xml_parser_state_record_error(SkiaRsXmlParserState* state,
                                           int32_t native_code,
                                           int32_t line,
                                           int32_t column);

// SkDOM
SkiaRsXmlDomBuilder* skia_rs_xml_dom_builder_new();
void skia_rs_xml_dom_builder_destroy(SkiaRsXmlDomBuilder* b);
void skia_rs_xml_dom_builder_start_element(SkiaRsXmlDomBuilder* b,
                                           const uint8_t* elem,
                                           size_t elem_len,
                                           const uint8_t* const* attr_names,
                                           const size_t* attr_name_lens,
                                           const uint8_t* const* attr_vals,
                                           const size_t* attr_val_lens,
                                           size_t attr_count);
void skia_rs_xml_dom_builder_end_element(SkiaRsXmlDomBuilder* b);
void skia_rs_xml_dom_builder_on_text(SkiaRsXmlDomBuilder* b,
                                     const uint8_t* text,
                                     size_t text_len);
SkiaRsXmlDom* skia_rs_xml_dom_builder_finish(SkiaRsXmlDomBuilder* b);

void skia_rs_xml_dom_destroy(SkiaRsXmlDom* dom);
const SkDOMNode* skia_rs_xml_dom_get_root(const SkiaRsXmlDom* dom);
uint8_t skia_rs_xml_dom_node_type(const SkDOMNode* node);
const char* skia_rs_xml_dom_node_name(const SkDOMNode* node);
const SkDOMNode* skia_rs_xml_dom_first_child(const SkDOMNode* node, const char* elem);
const SkDOMNode* skia_rs_xml_dom_next_sibling(const SkDOMNode* node, const char* elem);
const char* skia_rs_xml_dom_find_attr(const SkDOMNode* node, const char* attr_name);
void skia_rs_xml_dom_attr_range(const SkDOMNode* node,
                                const SkDOMAttr** out_begin,
                                const SkDOMAttr** out_end);
const SkDOMAttr* skia_rs_xml_dom_first_attr(const SkDOMNode* node);
const SkDOMAttr* skia_rs_xml_dom_next_attr(const SkDOMNode* node, const SkDOMAttr* attr);
int32_t skia_rs_xml_dom_count_children(const SkDOMNode* node, const char* elem);
bool skia_rs_xml_dom_find_s32(const SkDOMNode* node, const char* name, int32_t* out);
bool skia_rs_xml_dom_find_scalars(const SkDOMNode* node,
                                  const char* name,
                                  float* out,
                                  int32_t count);
bool skia_rs_xml_dom_find_hex(const SkDOMNode* node, const char* name, uint32_t* out);
bool skia_rs_xml_dom_find_bool(const SkDOMNode* node, const char* name, bool* out);
int32_t skia_rs_xml_dom_find_list(const SkDOMNode* node, const char* name, const char* list);
bool skia_rs_xml_dom_has_attr(const SkDOMNode* node, const char* name, const char* value);
bool skia_rs_xml_dom_has_s32(const SkDOMNode* node, const char* name, int32_t target);
bool skia_rs_xml_dom_has_scalar(const SkDOMNode* node, const char* name, float target);
bool skia_rs_xml_dom_has_hex(const SkDOMNode* node, const char* name, uint32_t target);
bool skia_rs_xml_dom_has_bool(const SkDOMNode* node, const char* name, bool target);

// SkXMLWriter / SkXMLStreamWriter
const char* skia_rs_xml_writer_header();
bool skia_rs_xml_writer_escape_markup(const uint8_t* src,
                                      size_t len,
                                      SkiaRsXmlJsonBytes* out);
void skia_rs_xml_writer_format_s32(int32_t value, SkiaRsXmlJsonBytes* out);
void skia_rs_xml_writer_format_hex(uint32_t value, int32_t min_digits, SkiaRsXmlJsonBytes* out);
void skia_rs_xml_writer_format_scalar(float value, SkiaRsXmlJsonBytes* out);
void skia_rs_xml_writer_format_header(uint32_t flags, SkiaRsXmlJsonBytes* out);
void skia_rs_xml_writer_format_start_elem(const uint8_t* name,
                                          size_t name_len,
                                          size_t level,
                                          bool is_first_child,
                                          uint32_t flags,
                                          SkiaRsXmlJsonBytes* out);
void skia_rs_xml_writer_format_attr(const uint8_t* name,
                                    size_t name_len,
                                    const uint8_t* val,
                                    size_t val_len,
                                    SkiaRsXmlJsonBytes* out);
void skia_rs_xml_writer_format_text(const uint8_t* text,
                                    size_t text_len,
                                    size_t elem_depth,
                                    bool needs_close_open_tag,
                                    uint32_t flags,
                                    SkiaRsXmlJsonBytes* out);
void skia_rs_xml_writer_format_end_elem(const uint8_t* name,
                                        size_t name_len,
                                        size_t remaining_depth,
                                        bool has_children_or_text,
                                        uint32_t flags,
                                        SkiaRsXmlJsonBytes* out);

}  // extern "C"

struct OwnedBytes {
    SkiaRsXmlJsonBytes buf{nullptr, 0, 0};
    ~OwnedBytes() { skia_rs_xml_json_free_bytes(buf); }
    const char* c_str() const { return reinterpret_cast<const char*>(buf.ptr); }
};

struct DomHolder {
    SkiaRsXmlDom* fDom;
    explicit DomHolder(SkiaRsXmlDom* dom) : fDom(dom) {}
    ~DomHolder() { skia_rs_xml_dom_destroy(fDom); }
};

static uint64_t get_time_bits() {
    double nsecs = SkTime::GetNSecs();
    return sk_bit_cast<uint64_t>(nsecs);
}

#if defined(SK_EXPAT_HAS_HASH_SALT_16_BYTES)
static const std::array<uint8_t, 16>& get_hash_salt() {
    static const std::array<uint8_t, 16> s_salt = []() {
        std::array<uint8_t, 16> salt{};
        skia_rs_xml_hash_salt_16(get_time_bits(), salt.data());
        return salt;
    }();
    return s_salt;
}
#else
static uint32_t get_hash_salt() {
    static const uint32_t s_salt = skia_rs_xml_hash_salt_u32(get_time_bits());
    return s_salt;
}
#endif

const XML_Memory_Handling_Suite sk_XML_alloc = {
    sk_malloc_throw,
    sk_realloc_throw,
    sk_free
};

}  // anonymous namespace

// ============================================================================
// SkXMLParserError & SkXMLParser
// ============================================================================

SkXMLParserError::SkXMLParserError()
    : fCode(kNoError), fLineNumber(-1), fNativeCode(-1) {
    this->reset();
}

SkXMLParserError::~SkXMLParserError() {}

void SkXMLParserError::getErrorString(SkString* str) const {
    SkASSERT(str);
    if (fCode != kNoError) {
        OwnedBytes formatted;
        skia_rs_xml_error_format(
                static_cast<int32_t>(fCode),
                reinterpret_cast<const uint8_t*>(fNoun.c_str()),
                fNoun.size(),
                &formatted.buf);
        if (formatted.buf.len > 0) {
            str->append(formatted.c_str(), formatted.buf.len);
        }
    } else {
        SkString temp;
        SkXMLParser::GetNativeErrorString(fNativeCode, &temp);
        str->append(temp);
    }
}

void SkXMLParserError::reset() {
    fCode = kNoError;
    fLineNumber = -1;
    fNativeCode = -1;
}

struct SkXMLParser::ParsingContext {
    SK_ONLY_STACK_ALLOCATABLE;

    explicit ParsingContext(SkXMLParser* parser)
        : fXMLParser(XML_ParserCreate_MM(nullptr, &sk_XML_alloc, nullptr))
        , fParser(parser)
        , fRustState(skia_rs_xml_parser_state_new()) {}

    ~ParsingContext() { skia_rs_xml_parser_state_destroy(fRustState); }

    static void XMLCALL start_element_handler(void* data,
                                              const char* tag,
                                              const char** attributes) {
        auto* ctx = static_cast<ParsingContext*>(data);
        ctx->flushText();

        skia_private::STArray<16, Attribute> attrs;
        for (size_t i = 0; attributes[i]; i += 2) {
            attrs.push_back({attributes[i], attributes[i + 1]});
        }
        ctx->fParser->onStartElement(tag, attrs);
    }

    static void XMLCALL end_element_handler(void* data, const char* tag) {
        auto* ctx = static_cast<ParsingContext*>(data);
        ctx->flushText();

        ctx->fParser->onEndElement(tag);
    }

    static void XMLCALL text_handler(void* data, const char* txt, int len) {
        auto* ctx = static_cast<ParsingContext*>(data);
        skia_rs_xml_parser_state_append_text(
                ctx->fRustState,
                reinterpret_cast<const uint8_t*>(txt),
                SkTo<size_t>(len));
    }

    static void XMLCALL entity_decl_handler(void* data,
                                            const XML_Char* entityName,
                                            int /*is_parameter_entity*/,
                                            const XML_Char* /*value*/,
                                            int /*value_length*/,
                                            const XML_Char* /*base*/,
                                            const XML_Char* /*systemId*/,
                                            const XML_Char* /*publicId*/,
                                            const XML_Char* /*notationName*/) {
        auto* ctx = static_cast<ParsingContext*>(data);
        SkDEBUGF("'%s' entity declaration found, stopping processing", entityName);
        if (skia_rs_xml_parser_state_on_entity_decl(ctx->fRustState)) {
            XML_StopParser(ctx->fXMLParser, XML_FALSE);
        }
    }

    SkAutoTCallVProc<std::remove_pointer_t<XML_Parser>, XML_ParserFree> fXMLParser;
    SkXMLParser* const fParser;
    SkiaRsXmlParserState* fRustState;

private:
    void flushText() {
        if (skia_rs_xml_parser_state_has_text(fRustState)) {
            size_t len = 0;
            const uint8_t* ptr = skia_rs_xml_parser_state_text_ptr(fRustState, &len);
            fParser->onText(std::string_view(reinterpret_cast<const char*>(ptr), len));
            skia_rs_xml_parser_state_clear_text(fRustState);
        }
    }
};

SkXMLParser::SkXMLParser(SkXMLParserError* parserError) : fError(parserError) {}

SkXMLParser::~SkXMLParser() {}

bool SkXMLParser::parse(SkStream& docStream) {
    ParsingContext ctx(this);
    if (!ctx.fXMLParser) {
        SkDEBUGF("could not create XML parser\n");
        return false;
    }

#if defined(SK_EXPAT_HAS_HASH_SALT_16_BYTES)
    XML_SetHashSalt16Bytes(ctx.fXMLParser, get_hash_salt().data());
#else
    XML_SetHashSalt(ctx.fXMLParser, get_hash_salt());
#endif

    XML_SetUserData(ctx.fXMLParser, &ctx);
    XML_SetElementHandler(ctx.fXMLParser,
                          ParsingContext::start_element_handler,
                          ParsingContext::end_element_handler);
    XML_SetCharacterDataHandler(ctx.fXMLParser, ParsingContext::text_handler);

    // Disable entity processing to inhibit internal entity expansion (CVE-2013-0340).
    XML_SetEntityDeclHandler(ctx.fXMLParser, ParsingContext::entity_decl_handler);

    XML_Status status = XML_STATUS_OK;
    if (docStream.getMemoryBase() && docStream.hasLength()) {
        const char* base = reinterpret_cast<const char*>(docStream.getMemoryBase());
        status = XML_Parse(ctx.fXMLParser,
                           base + docStream.getPosition(),
                           docStream.getLength() - docStream.getPosition(),
                           true);
    } else {
        static constexpr int kBufferSize = 4096;
        bool done = false;
        do {
            void* buffer = XML_GetBuffer(ctx.fXMLParser, kBufferSize);
            if (!buffer) {
                SkDEBUGF("could not buffer enough to continue\n");
                return false;
            }

            size_t len = docStream.read(buffer, kBufferSize);
            done = docStream.isAtEnd();
            status = XML_ParseBuffer(ctx.fXMLParser, SkToS32(len), done);
            if (XML_STATUS_ERROR == status) {
                break;
            }
        } while (!done);
    }
    if (XML_STATUS_ERROR == status) {
        XML_Error error = XML_GetErrorCode(ctx.fXMLParser);
        int line = static_cast<int>(sk_xml_current_line(ctx.fXMLParser));
        int column = static_cast<int>(sk_xml_current_column(ctx.fXMLParser));
        skia_rs_xml_parser_state_record_error(ctx.fRustState, static_cast<int32_t>(error),
                                              line, column);
#if defined(SK_DEBUG)
        const XML_LChar* errorString = XML_ErrorString(error);
        SkDEBUGF("parse error @%d:%d: %d (%s).\n", line, column, error, errorString);
#endif
        return false;
    }

    return true;
}

bool SkXMLParser::parse(const char doc[], size_t len) {
    SkMemoryStream docStream(doc, len);
    return this->parse(docStream);
}

void SkXMLParser::GetNativeErrorString(int /*error*/, SkString* /*str*/) {}

void SkXMLParser::onStartElement(std::string_view /*elem*/,
                                 SkSpan<const Attribute> /*attributes*/) {}
void SkXMLParser::onEndElement(std::string_view /*elem*/) {}
void SkXMLParser::onText(std::string_view /*text*/) {}

// ============================================================================
// SkDOM
// ============================================================================

namespace {

class SkDOMParser final : public SkXMLParser {
public:
    SkDOMParser() : SkXMLParser(&fParserError), fBuilder(skia_rs_xml_dom_builder_new()) {}
    ~SkDOMParser() override { skia_rs_xml_dom_builder_destroy(fBuilder); }

    SkiaRsXmlDom* finishDom() {
        SkiaRsXmlDomBuilder* b = fBuilder;
        fBuilder = nullptr;
        return skia_rs_xml_dom_builder_finish(b);
    }

    SkXMLParserError fParserError;

protected:
    void onStartElement(std::string_view elem, SkSpan<const Attribute> attributes) override {
        const size_t n = attributes.size();
        skia_private::STArray<16, const uint8_t*> names;
        skia_private::STArray<16, size_t> nameLens;
        skia_private::STArray<16, const uint8_t*> vals;
        skia_private::STArray<16, size_t> valLens;
        names.reserve_exact(SkToInt(n));
        nameLens.reserve_exact(SkToInt(n));
        vals.reserve_exact(SkToInt(n));
        valLens.reserve_exact(SkToInt(n));
        for (const auto& a : attributes) {
            names.push_back(reinterpret_cast<const uint8_t*>(a.fName.data()));
            nameLens.push_back(a.fName.size());
            vals.push_back(reinterpret_cast<const uint8_t*>(a.fValue.data()));
            valLens.push_back(a.fValue.size());
        }
        skia_rs_xml_dom_builder_start_element(
                fBuilder,
                reinterpret_cast<const uint8_t*>(elem.data()),
                elem.size(),
                names.data(),
                nameLens.data(),
                vals.data(),
                valLens.data(),
                n);
    }

    void onEndElement(std::string_view /*elem*/) override {
        skia_rs_xml_dom_builder_end_element(fBuilder);
    }

    void onText(std::string_view text) override {
        skia_rs_xml_dom_builder_on_text(
                fBuilder,
                reinterpret_cast<const uint8_t*>(text.data()),
                text.size());
    }

private:
    SkiaRsXmlDomBuilder* fBuilder;
};

}  // anonymous namespace

static constexpr size_t kDomMinChunkSize = 4096;

SkDOM::SkDOM() : fAlloc(kDomMinChunkSize), fRoot(nullptr) {}

SkDOM::~SkDOM() {
    fRoot = nullptr;
}

const SkDOM::Node* SkDOM::getRootNode() const {
    return fRoot;
}

const SkDOM::Node* SkDOM::getFirstChild(const Node* node, const char name[]) const {
    SkASSERT(node);
    return skia_rs_xml_dom_first_child(node, name);
}

const SkDOM::Node* SkDOM::getNextSibling(const Node* node, const char name[]) const {
    SkASSERT(node);
    return skia_rs_xml_dom_next_sibling(node, name);
}

SkDOM::Type SkDOM::getType(const Node* node) const {
    SkASSERT(node);
    return static_cast<Type>(skia_rs_xml_dom_node_type(node));
}

const char* SkDOM::getName(const Node* node) const {
    SkASSERT(node);
    return skia_rs_xml_dom_node_name(node);
}

const char* SkDOM::findAttr(const Node* node, const char name[]) const {
    SkASSERT(node);
    return skia_rs_xml_dom_find_attr(node, name);
}

const SkDOM::Attr* SkDOM::getFirstAttr(const Node* node) const {
    SkASSERT(node);
    return skia_rs_xml_dom_first_attr(node);
}

const SkDOM::Attr* SkDOM::getNextAttr(const Node* node, const Attr* attr) const {
    SkASSERT(node);
    return skia_rs_xml_dom_next_attr(node, attr);
}

const char* SkDOM::getAttrName(const Node* node, const Attr* attr) const {
    SkASSERT(node);
    SkASSERT(attr);
    return attr->fName;
}

const char* SkDOM::getAttrValue(const Node* node, const Attr* attr) const {
    SkASSERT(node);
    SkASSERT(attr);
    return attr->fValue;
}

SkDOM::AttrIter::AttrIter(const SkDOM&, const SkDOM::Node* node) {
    SkASSERT(node);
    skia_rs_xml_dom_attr_range(node, &fAttr, &fStop);
}

const char* SkDOM::AttrIter::next(const char** value) {
    const char* name = nullptr;
    if (fAttr < fStop) {
        name = fAttr->fName;
        if (value) {
            *value = fAttr->fValue;
        }
        fAttr += 1;
    }
    return name;
}

const SkDOM::Node* SkDOM::build(SkStream& docStream, int* errorOnLineNumber) {
    fRoot = nullptr;
    fAlloc.reset();

    SkDOMParser parser;
    if (!parser.parse(docStream)) {
        if (errorOnLineNumber) {
            *errorOnLineNumber = parser.fParserError.getLineNumber();
        }
        return nullptr;
    }

    SkiaRsXmlDom* dom = parser.finishDom();
    if (!dom) {
        if (errorOnLineNumber) {
            *errorOnLineNumber = parser.fParserError.getLineNumber();
        }
        return nullptr;
    }

    fAlloc.make<DomHolder>(dom);
    if (errorOnLineNumber) {
        *errorOnLineNumber = -1;  // success
    }
    fRoot = const_cast<Node*>(skia_rs_xml_dom_get_root(dom));
    return fRoot;
}

int SkDOM::countChildren(const Node* node, const char elem[]) const {
    SkASSERT(node);
    return skia_rs_xml_dom_count_children(node, elem);
}

bool SkDOM::findS32(const Node* node, const char name[], int32_t* value) const {
    SkASSERT(node);
    return skia_rs_xml_dom_find_s32(node, name, value);
}

bool SkDOM::findScalars(const Node* node, const char name[], SkScalar value[], int count) const {
    SkASSERT(node);
    return skia_rs_xml_dom_find_scalars(node, name, value, count);
}

bool SkDOM::findHex(const Node* node, const char name[], uint32_t* value) const {
    SkASSERT(node);
    return skia_rs_xml_dom_find_hex(node, name, value);
}

bool SkDOM::findBool(const Node* node, const char name[], bool* value) const {
    SkASSERT(node);
    return skia_rs_xml_dom_find_bool(node, name, value);
}

int SkDOM::findList(const Node* node, const char name[], const char list[]) const {
    SkASSERT(node);
    return skia_rs_xml_dom_find_list(node, name, list);
}

bool SkDOM::hasAttr(const Node* node, const char name[], const char value[]) const {
    SkASSERT(node);
    return skia_rs_xml_dom_has_attr(node, name, value);
}

bool SkDOM::hasS32(const Node* node, const char name[], int32_t target) const {
    SkASSERT(node);
    return skia_rs_xml_dom_has_s32(node, name, target);
}

bool SkDOM::hasScalar(const Node* node, const char name[], SkScalar target) const {
    SkASSERT(node);
    return skia_rs_xml_dom_has_scalar(node, name, target);
}

bool SkDOM::hasHex(const Node* node, const char name[], uint32_t target) const {
    SkASSERT(node);
    return skia_rs_xml_dom_has_hex(node, name, target);
}

bool SkDOM::hasBool(const Node* node, const char name[], bool target) const {
    SkASSERT(node);
    return skia_rs_xml_dom_has_bool(node, name, target);
}

// ============================================================================
// SkXMLWriter & SkXMLStreamWriter
// ============================================================================

SkXMLWriter::SkXMLWriter(bool doEscapeMarkup) : fDoEscapeMarkup(doEscapeMarkup) {}

SkXMLWriter::~SkXMLWriter() {
    SkASSERT(fElems.empty());
}

void SkXMLWriter::flush() {
    while (!fElems.empty()) {
        this->endElement();
    }
}

void SkXMLWriter::addAttribute(const char name[], const char value[]) {
    this->addAttributeLen(name, value, strlen(value));
}

void SkXMLWriter::addS32Attribute(const char name[], int32_t value) {
    OwnedBytes formatted;
    skia_rs_xml_writer_format_s32(value, &formatted.buf);
    this->addAttribute(name, formatted.c_str());
}

void SkXMLWriter::addHexAttribute(const char name[], uint32_t value, int minDigits) {
    OwnedBytes formatted;
    skia_rs_xml_writer_format_hex(value, minDigits, &formatted.buf);
    this->addAttribute(name, formatted.c_str());
}

void SkXMLWriter::addScalarAttribute(const char name[], SkScalar value) {
    OwnedBytes formatted;
    skia_rs_xml_writer_format_scalar(value, &formatted.buf);
    this->addAttribute(name, formatted.c_str());
}

void SkXMLWriter::addText(const char text[], size_t length) {
    if (fElems.empty()) {
        return;
    }

    this->onAddText(text, length);
    fElems.back()->fHasText = true;
}

void SkXMLWriter::doEnd(Elem* elem) {
    delete elem;
}

bool SkXMLWriter::doStart(const char name[], size_t length) {
    int level = fElems.size();
    bool firstChild = level > 0 && !fElems[level - 1]->fHasChildren;
    if (firstChild) {
        fElems[level - 1]->fHasChildren = true;
    }
    Elem** elem = fElems.append();
    *elem = new Elem(name, length);
    return firstChild;
}

SkXMLWriter::Elem* SkXMLWriter::getEnd() {
    Elem* elem = fElems.back();
    fElems.pop_back();
    return elem;
}

const char* SkXMLWriter::getHeader() {
    return skia_rs_xml_writer_header();
}

void SkXMLWriter::startElement(const char name[]) {
    this->startElementLen(name, strlen(name));
}

void SkXMLWriter::addAttributeLen(const char name[], const char value[], size_t length) {
    if (fDoEscapeMarkup) {
        OwnedBytes escaped;
        if (skia_rs_xml_writer_escape_markup(
                    reinterpret_cast<const uint8_t*>(value), length, &escaped.buf)) {
            this->onAddAttributeLen(name, escaped.c_str(), escaped.buf.len);
            return;
        }
    }
    this->onAddAttributeLen(name, value, length);
}

void SkXMLWriter::startElementLen(const char elem[], size_t length) {
    this->onStartElementLen(elem, length);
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
        const char* name;
        const char* value;
        while ((name = iter.next(&value)) != nullptr) {
            w->addAttribute(name, value);
        }
    }

    node = dom.getFirstChild(node, nullptr);
    while (node) {
        write_dom(dom, node, w, false);
        node = dom.getNextSibling(node, nullptr);
    }

    if (!skipRoot) {
        w->endElement();
    }
}

void SkXMLWriter::writeDOM(const SkDOM& dom, const SkDOM::Node* node, bool skipRoot) {
    if (node) {
        write_dom(dom, node, this, skipRoot);
    }
}

void SkXMLWriter::writeHeader() {}

SkXMLStreamWriter::SkXMLStreamWriter(SkWStream* stream, uint32_t flags)
    : fStream(*stream), fFlags(flags) {}

SkXMLStreamWriter::~SkXMLStreamWriter() {
    this->flush();
}

void SkXMLStreamWriter::onAddAttributeLen(const char name[], const char value[], size_t length) {
    SkASSERT(!fElems.back()->fHasChildren && !fElems.back()->fHasText);
    OwnedBytes chunk;
    skia_rs_xml_writer_format_attr(
            reinterpret_cast<const uint8_t*>(name),
            strlen(name),
            reinterpret_cast<const uint8_t*>(value),
            length,
            &chunk.buf);
    fStream->write(chunk.buf.ptr, chunk.buf.len);
}

void SkXMLStreamWriter::onAddText(const char text[], size_t length) {
    Elem* elem = fElems.back();
    bool needsClose = !elem->fHasChildren && !elem->fHasText;
    OwnedBytes chunk;
    skia_rs_xml_writer_format_text(
            reinterpret_cast<const uint8_t*>(text),
            length,
            static_cast<size_t>(fElems.size()),
            needsClose,
            fFlags,
            &chunk.buf);
    fStream->write(chunk.buf.ptr, chunk.buf.len);
}

void SkXMLStreamWriter::onEndElement() {
    Elem* elem = this->getEnd();
    OwnedBytes chunk;
    skia_rs_xml_writer_format_end_elem(
            reinterpret_cast<const uint8_t*>(elem->fName.c_str()),
            elem->fName.size(),
            static_cast<size_t>(fElems.size()),
            elem->fHasChildren || elem->fHasText,
            fFlags,
            &chunk.buf);
    fStream->write(chunk.buf.ptr, chunk.buf.len);
    this->doEnd(elem);
}

void SkXMLStreamWriter::onStartElementLen(const char name[], size_t length) {
    size_t level = static_cast<size_t>(fElems.size());
    bool firstChild = this->doStart(name, length);
    OwnedBytes chunk;
    skia_rs_xml_writer_format_start_elem(
            reinterpret_cast<const uint8_t*>(name),
            length,
            level,
            firstChild,
            fFlags,
            &chunk.buf);
    fStream->write(chunk.buf.ptr, chunk.buf.len);
}

void SkXMLStreamWriter::writeHeader() {
    OwnedBytes chunk;
    skia_rs_xml_writer_format_header(fFlags, &chunk.buf);
    fStream->write(chunk.buf.ptr, chunk.buf.len);
}

void SkXMLStreamWriter::newline() {
    if (!(fFlags & kNoPretty_Flag)) {
        fStream->newline();
    }
}

void SkXMLStreamWriter::tab(int level) {
    if (!(fFlags & kNoPretty_Flag)) {
        for (int i = 0; i < level; i++) {
            fStream->writeText("\t");
        }
    }
}
