/*
 * Copyright (c) 2026 NedcloarBR
 *
 * This program is free software; you can redistribute it and/or modify it
 * under the terms and conditions of the GNU General Public License,
 * version 2, as published by the Free Software Foundation.
 *
 * This program is distributed in the hope it will be useful, but WITHOUT
 * ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
 * FITNESS FOR A PARTICULAR PURPOSE.  See the GNU General Public License for
 * more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <http://www.gnu.org/licenses/>.
 */
#include <ui/widgets.hpp>
#include <algorithm>
#include <cmath>
#include <unordered_map>
#include <vector>

namespace ui {

    namespace {

        bool IsUtf8Continuation(char c) {
            return (static_cast<u8>(c) & 0xC0) == 0x80;
        }

        /* Screens are rebuilt on every move (Plutonium cannot remove single elements), and a TextBlock renders its text */
        /* three times as it is made (text, font, color): on a list that was ~100 texts per move. The texts are kept and */
        /* given again on the next build; a text shown twice in one build gets a block per place. */
        struct CachedText {
            pu::ui::elm::TextBlock::Ref block;
            u64 used_in;
        };

        constexpr size_t MaxCachedTexts = 768;
        constexpr size_t MaxCopiesPerText = 8;
        constexpr size_t MaxFitted = 2048;

        std::unordered_map<std::string, std::vector<CachedText>> g_texts;
        std::unordered_map<std::string, std::string> g_fitted;
        u64 g_build = 1;

        pu::ui::elm::TextBlock::Ref TextBlockFor(const std::string &text, const std::string &font, pu::ui::Color color) {
            std::string key = font;
            key += '\x1f';
            key.append(reinterpret_cast<const char *>(std::addressof(color)), sizeof(color));
            key += '\x1f';
            key += text;
            auto &copies = g_texts[key];
            for (auto &copy : copies) {
                if (copy.used_in != g_build) {
                    copy.used_in = g_build;
                    return copy.block;
                }
            }
            auto block = pu::ui::elm::TextBlock::New(0, 0, text);
            block->SetFont(font);
            block->SetColor(color);
            if (copies.size() < MaxCopiesPerText) {
                copies.push_back({ block, g_build });
            }
            return block;
        }

    }

    void NewBuild() {
        ++g_build;
        if (g_texts.size() > MaxCachedTexts) {
            /* The texts no recent build used go first; if that is not enough, all of them. */
            for (auto it = g_texts.begin(); it != g_texts.end();) {
                const bool recent = std::any_of(it->second.begin(), it->second.end(), [](const CachedText &copy) { return copy.used_in + 4 >= g_build; });
                it = recent ? std::next(it) : g_texts.erase(it);
            }
            if (g_texts.size() > MaxCachedTexts) {
                g_texts.clear();
            }
        }
        if (g_fitted.size() > MaxFitted) {
            g_fitted.clear();
        }
    }

    std::string Fit(const std::string &text, u32 size, double max_width) {
        const std::string font = Font(size);
        const s32 limit = S(max_width);
        if (max_width <= 0) {
            return text;
        }
        std::string key = std::to_string(size) + '\x1f' + std::to_string(limit) + '\x1f' + text;
        if (const auto found = g_fitted.find(key); found != g_fitted.end()) {
            return found->second;
        }
        if (pu::ui::render::GetTextWidth(font, text) <= limit) {
            g_fitted.emplace(std::move(key), text);
            return text;
        }

        /* Longest prefix, cut on a code point, that fits with the ellipsis. */
        std::vector<size_t> cuts;
        for (size_t i = 1; i < text.size(); ++i) {
            if (!IsUtf8Continuation(text[i])) {
                cuts.push_back(i);
            }
        }
        size_t low = 0, high = cuts.size();
        while (low < high) {
            const size_t middle = (low + high) / 2;
            if (pu::ui::render::GetTextWidth(font, text.substr(0, cuts[middle]) + "…") <= limit) {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        std::string fitted = low > 0 ? text.substr(0, cuts[low - 1]) : std::string();
        while (!fitted.empty() && fitted.back() == ' ') {
            fitted.pop_back();
        }
        fitted += "…";
        g_fitted.emplace(std::move(key), fitted);
        return fitted;
    }

    std::vector<std::string> WrapLines(const std::string &text, u32 size, double max_width, size_t max_lines) {
        const std::string font = Font(size);
        const s32 limit = S(max_width);
        std::vector<std::string> lines;
        std::string line;
        size_t position = 0;
        while (position < text.size()) {
            const size_t space = text.find(' ', position);
            const std::string word = text.substr(position, space == std::string::npos ? std::string::npos : space - position);
            position = space == std::string::npos ? text.size() : space + 1;

            const std::string candidate = line.empty() ? word : line + " " + word;
            if (line.empty() || pu::ui::render::GetTextWidth(font, candidate) <= limit) {
                line = candidate;
                continue;
            }
            if (lines.size() + 1 == max_lines) {
                /* Out of lines: the rest goes on the last one, cut with an ellipsis. */
                line = candidate + (position < text.size() ? " " + text.substr(position) : std::string());
                position = text.size();
                break;
            }
            lines.push_back(line);
            line = word;
        }
        if (!line.empty()) {
            lines.push_back(Fit(line, size, max_width));
        }
        return lines;
    }

    pu::ui::elm::TextBlock::Ref AddText(pu::ui::Layout &layout, double x, double y, const std::string &text, u32 size, pu::ui::Color color,
                                        Align align, double max_width) {
        auto block = TextBlockFor(Fit(text, size, max_width), Font(size), color);
        block->SetY(S(y));

        const s32 width = block->GetWidth();
        switch (align) {
            case Align::Left:   block->SetX(S(x));             break;
            case Align::Center: block->SetX(S(x) - width / 2); break;
            case Align::Right:  block->SetX(S(x) - width);     break;
        }
        layout.Add(block);
        return block;
    }

    void AddPaint(pu::ui::Layout &layout, std::function<void()> paint) {
        layout.Add(draw::Painter::New(std::move(paint)));
    }

    pu::ui::elm::Image::Ref AddImage(pu::ui::Layout &layout, pu::sdl2::TextureHandle::Ref texture, double x, double y, double size) {
        auto image = pu::ui::elm::Image::New(S(x), S(y), texture);
        image->SetWidth(S(size));
        image->SetHeight(S(size));
        layout.Add(image);
        return image;
    }

    pu::ui::elm::TextBlock::Ref AddButtonHint(pu::ui::Layout &layout, double cx, double cy, const std::string &label) {
        auto text = TextBlockFor(label, Font(13), color::Ground);
        const double width = label.size() > 1 ? text->GetWidth() / Scale + 14 : 24;
        AddPaint(layout, [cx, cy, width]() { draw::ButtonGlyph(cx, cy, width); });
        text->SetX(S(cx) - text->GetWidth() / 2);
        text->SetY(S(cy) - text->GetHeight() / 2);
        layout.Add(text);
        return text;
    }

    double AddHintBar(pu::ui::Layout &layout, double right, double cy, const std::vector<Hint> &hints, pu::ui::Color text_color) {
        double x = right;
        for (const auto &hint : hints) {
            const auto text = AddText(layout, x, cy - 10, hint.text, 14, text_color, Align::Right);
            x -= text->GetWidth() / Scale + 8;
            const double glyph = hint.button.size() > 1 ? pu::ui::render::GetTextWidth(Font(13), hint.button) / Scale + 14 : 24;
            AddButtonHint(layout, x - glyph / 2, cy, hint.button);
            x -= glyph + 26;
        }
        return x;
    }

    TouchGesture::Event TouchGesture::Update(const pu::ui::TouchPoint &touch) {
        if (!touch.IsEmpty()) {
            const double px = touch.x / Scale, py = touch.y / Scale;
            if (!this->down) {
                this->down = true;
                this->start_x = px;
                this->start_y = py;
            }
            this->x = px;
            this->y = py;
            return {};
        }
        if (!this->down) {
            return {};
        }
        this->down = false;
        constexpr double Swipe = 60;
        const double dx = this->x - this->start_x, dy = this->y - this->start_y;
        if (std::abs(dx) >= Swipe || std::abs(dy) >= Swipe) {
            return { Event::Kind::Swipe, dx, dy };
        }
        return { Event::Kind::Tap, this->start_x, this->start_y };
    }

    bool Tap(const std::vector<TapTarget> &targets, double x, double y) {
        for (auto it = targets.rbegin(); it != targets.rend(); ++it) {
            if (it->Contains(x, y)) {
                const auto run = it->on_tap;
                run();
                return true;
            }
        }
        return false;
    }

}
