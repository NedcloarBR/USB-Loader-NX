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
#include <game_library.hpp>
#include <algorithm>
#include <gametdb.hpp>
#include <cmath>
#include <cstring>
#include <cinttypes>
#include <cstdio>
#include <cstdlib>
#include <memory>
#include <string>
#include <vector>
#include <sys/stat.h>
#include <SDL2/SDL_image.h>
#include <ui/theme.hpp>
#include <sd_files.hpp>
#include <manager_settings.hpp>

namespace library {

    namespace {

        /* Decoded on the CPU so the corners can be rounded once, with an antialiased edge, instead of on every frame. */
        pu::sdl2::TextureHandle::Ref LoadRoundedIcon(const void *jpeg, size_t size) {
            SDL_Surface *decoded = IMG_Load_RW(SDL_RWFromConstMem(jpeg, static_cast<int>(size)), 1);
            if (decoded == nullptr) {
                return nullptr;
            }
            SDL_Surface *surface = SDL_ConvertSurfaceFormat(decoded, SDL_PIXELFORMAT_RGBA32, 0);
            SDL_FreeSurface(decoded);
            if (surface == nullptr) {
                return nullptr;
            }

            const int width = surface->w, height = surface->h;
            const double radius = std::min(width, height) * ui::IconCornerRatio;
            SDL_LockSurface(surface);
            for (int y = 0; y < height; ++y) {
                u8 *row = static_cast<u8 *>(surface->pixels) + y * surface->pitch;
                for (int x = 0; x < width; ++x) {
                    /* Only the corner squares: distance to the corner circle's center gives the pixel's coverage. */
                    const double cx = x + 0.5 < radius ? radius : (x + 0.5 > width - radius ? width - radius : x + 0.5);
                    const double cy = y + 0.5 < radius ? radius : (y + 0.5 > height - radius ? height - radius : y + 0.5);
                    const double distance = std::hypot(x + 0.5 - cx, y + 0.5 - cy);
                    if (distance > radius - 0.5) {
                        const double coverage = std::clamp(radius - distance + 0.5, 0.0, 1.0);
                        row[x * 4 + 3] = static_cast<u8>(row[x * 4 + 3] * coverage);
                    }
                }
            }
            SDL_UnlockSurface(surface);

            SDL_Texture *texture = SDL_CreateTextureFromSurface(pu::ui::render::GetMainRenderer(), surface);
            SDL_FreeSurface(surface);
            if (texture == nullptr) {
                return nullptr;
            }
            SDL_SetTextureBlendMode(texture, SDL_BLENDMODE_BLEND);
            return pu::sdl2::TextureHandle::New(texture);
        }

        constexpr const char FavoritesSection[] = "favorites";

        /* usbloadernx/data/favorites.ini: "<application id> = 1" under [favorites], in the order they were added. */
        std::vector<u64> ReadFavorites(sd::IniFile *out_file = nullptr) {
            sd::IniFile file;
            sd::ReadIni(&file, sd::Path(usbl::paths::Favorites));

            std::vector<u64> favorites;
            if (const auto *entries = file.FindSection(FavoritesSection); entries != nullptr) {
                for (const auto &[key, value] : *entries) {
                    if (const u64 application_id = std::strtoull(key.c_str(), nullptr, 16); application_id != 0 && value == "1") {
                        favorites.push_back(application_id);
                    }
                }
            }
            if (out_file != nullptr) {
                *out_file = std::move(file);
            }
            return favorites;
        }

        PlayStats QueryPlayStats(u64 application_id) {
            PdmPlayStatistics statistics = {};
            if (R_FAILED(pdmqryQueryPlayStatisticsByApplicationId(application_id, false, &statistics))) {
                return {};
            }
            return { .play_time_ns = statistics.playtime, .launches = statistics.total_launches, .last_played = statistics.total_launches > 0 ? statistics.last_timestamp_user : 0 };
        }

        std::string Lowercase(std::string text) {
            for (char &c : text) {
                if (c >= 'A' && c <= 'Z') {
                    c = static_cast<char>(c - 'A' + 'a');
                }
            }
            return text;
        }

        /* The games' own icons, kept for when their drive is unplugged. */
        std::string IconCachePath(u64 application_id) {
            char path[96];
            std::snprintf(path, sizeof(path), "sdmc:%s/%016" PRIX64 ".jpg", usbl::paths::IconCacheDir, application_id);
            return path;
        }

        std::vector<u8> ReadFile(const std::string &path) {
            std::vector<u8> data;
            if (FILE *file = std::fopen(path.c_str(), "rb"); file != nullptr) {
                std::fseek(file, 0, SEEK_END);
                const long size = std::ftell(file);
                std::fseek(file, 0, SEEK_SET);
                if (size > 0 && static_cast<size_t>(size) <= usbl::protocol::MaxIconSize) {
                    data.resize(static_cast<size_t>(size));
                    data.resize(std::fread(data.data(), 1, data.size(), file));
                }
                std::fclose(file);
            }
            return data;
        }

        /* Written only when it changed (a new update may bring a new icon), to spare the SD card. */
        void CacheIcon(const std::string &path, const std::vector<u8> &jpeg) {
            if (ReadFile(path) == jpeg) {
                return;
            }
            sd::MakeDirectories(sd::Path(usbl::paths::IconCacheDir));
            if (FILE *file = std::fopen(path.c_str(), "wb"); file != nullptr) {
                std::fwrite(jpeg.data(), 1, jpeg.size(), file);
                std::fclose(file);
            }
        }

        /* The icon without the badge HOME shows: the SD card's copy, which is quick; from the drive (and then cached)
         * when there is none yet or the game changed (`fresh`: a new update may bring a new icon). */
        pu::sdl2::TextureHandle::Ref LoadPlainIcon(const usbl::GameStatus &status, bool fresh) {
            const std::string path = IconCachePath(status.application_id);
            std::vector<u8> jpeg = fresh ? std::vector<u8>() : ReadFile(path);
            if (jpeg.empty() && status.is_connected && R_SUCCEEDED(usbl::GetGameIcon(status.application_id, &jpeg)) && !jpeg.empty()) {
                CacheIcon(path, jpeg);
            }
            if (jpeg.empty() && fresh) {
                jpeg = ReadFile(path);
            }
            return jpeg.empty() ? nullptr : LoadRoundedIcon(jpeg.data(), jpeg.size());
        }

        /* Icons IconOf may still load in this frame: a few, so the screen keeps moving while a long library fills in. */
        constexpr s32 IconsPerFrame = 3;
        s32 g_icon_budget = IconsPerFrame;

        /* Games whose icon is read from the drive again the next time it is drawn (their content changed). */
        std::vector<u64> g_fresh_icons;

        void LoadControlData(Game *game, bool with_icon) {
            auto data = std::make_unique<NsApplicationControlData>();
            u64 size = 0;
            /* ns's cache first: Storage reads the Control NCA, from the drive for our games. */
            const auto read = [&](NsApplicationControlSource source) {
                return R_SUCCEEDED(nsGetApplicationControlData(source, game->status.application_id, data.get(), sizeof(*data), &size)) && size >= sizeof(data->nacp);
            };
            if (!read(NsApplicationControlSource_CacheOnly) && !read(NsApplicationControlSource_Storage)) {
                return;
            }

            /* The version players know ("1.0.2"), from the update when one is registered. */
            game->display_version.assign(data->nacp.display_version, strnlen(data->nacp.display_version, sizeof(data->nacp.display_version)));

            NacpLanguageEntry *entry = nullptr;
            if (R_SUCCEEDED(nacpGetLanguageEntry(&data->nacp, &entry)) && entry != nullptr && entry->name[0] != '\x00') {
                game->name = entry->name;
            }
            /* Plain names (titles_data_format 0); a compressed table (21.0.0+) leaves only the name in use. */
            game->names.clear();
            const size_t languages = data->nacp.titles_data_format == 0 ? std::size(data->nacp.lang_data.lang) : 0;
            for (size_t i = 0; i < languages; ++i) {
                const auto &language = data->nacp.lang_data.lang[i];
                const std::string name(language.name, strnlen(language.name, sizeof(language.name)));
                if (!name.empty() && std::find(game->names.begin(), game->names.end(), name) == game->names.end()) {
                    game->names.push_back(name);
                }
            }
            if (game->names.empty() && !game->name.empty()) {
                game->names.push_back(game->name);
            }

            const size_t icon_size = size - sizeof(data->nacp);
            if (with_icon && icon_size > 0) {
                game->icon = std::make_shared<Icon>(Icon{ .texture = LoadRoundedIcon(data->icon, icon_size), .tried = true });
            }
        }

        std::string FormatApplicationId(u64 application_id) {
            char text[17];
            std::snprintf(text, sizeof(text), "%016" PRIX64, application_id);
            return text;
        }

        /* What a game shows that only changes with its content: kept across reloads while the content stays the same. */
        bool SameContent(const usbl::GameStatus &a, const usbl::GameStatus &b) {
            return a.version == b.version && a.update_version == b.update_version && a.has_update == b.has_update &&
                   a.add_on_count == b.add_on_count && std::strncmp(a.file_name, b.file_name, sizeof(a.file_name)) == 0;
        }

        /* usbloadernx/logs/manager.log: how long each library load took, to compare before and after a change. */
        void LogLoad(size_t games, size_t read, u64 elapsed_ns) {
            sd::MakeDirectories(sd::Path(usbl::paths::LogsDir));
            static bool started = false;
            if (FILE *file = std::fopen(sd::Path(usbl::paths::ManagerLogFile).c_str(), started ? "a" : "w"); file != nullptr) {
                std::fprintf(file, "library: %zu games, %zu read, %" PRIu64 " ms\n", games, read, elapsed_ns / 1000000);
                std::fclose(file);
                started = true;
            }
        }

        /* The drive has an update the module has not registered yet (just plugged in, back from sleep): its version is
         * not known until then, and saying "update missing" meanwhile would be wrong. */
        bool IsBehindRequired(const usbl::GameStatus &status, u32 required) {
            if (status.has_update && status.update_version == 0) {
                return false;
            }
            return required > (status.has_update ? status.update_version : status.version);
        }

        bool IsAutoRegisterEnabled() {
            usbl::ConfigValue value = {};
            return R_SUCCEEDED(usbl::GetConfigValue(&value, usbl::ConfigKey::AutoRegister)) && value.enabled;
        }

    }

    pu::sdl2::TextureHandle::Ref LoadRoundedImage(const char *path) {
        FILE *file = std::fopen(path, "rb");
        if (file == nullptr) {
            return {};
        }
        std::vector<u8> data;
        u8 chunk[0x1000];
        for (size_t read; (read = std::fread(chunk, 1, sizeof(chunk), file)) > 0;) {
            data.insert(data.end(), chunk, chunk + read);
        }
        std::fclose(file);
        return data.empty() ? pu::sdl2::TextureHandle::Ref() : LoadRoundedIcon(data.data(), data.size());
    }

    SDL_Texture *IconOf(const Game &game) {
        Icon &icon = *game.icon;
        if (!icon.tried && g_icon_budget > 0) {
            --g_icon_budget;
            icon.tried = true;
            const u64 application_id = game.status.application_id;
            const auto fresh = std::find(g_fresh_icons.begin(), g_fresh_icons.end(), application_id);
            icon.texture = LoadPlainIcon(game.status, fresh != g_fresh_icons.end());
            if (fresh != g_fresh_icons.end()) {
                g_fresh_icons.erase(fresh);
            }
            /* No icon on the drive or the SD card (the game was never plugged in with this Manager): ns's own. */
            if (icon.texture == nullptr) {
                Game copy = game;
                LoadControlData(&copy, true);
                icon.texture = copy.icon->texture;
            }
        }
        return icon.texture != nullptr ? icon.texture->Get() : nullptr;
    }

    bool IsIconSettled(const Game &game) {
        return game.icon->tried;
    }

    void StartIconFrame() {
        g_icon_budget = IconsPerFrame;
    }

    Result LoadGames(const std::vector<Game> &previous, std::vector<Game> *out) {
        const u64 start = armTicksToNs(armGetSystemTick());
        std::vector<usbl::GameStatus> statuses;
        if (const Result rc = usbl::ListGames(&statuses); R_FAILED(rc)) {
            return rc;
        }

        const std::vector<u64> favorites = ReadFavorites();
        const bool has_play_records = R_SUCCEEDED(pdmqryInitialize());
        const bool has_versions = R_SUCCEEDED(avmInitialize());

        std::vector<Game> games;
        games.reserve(statuses.size());
        size_t read = 0;
        for (const auto &status : statuses) {
            const auto before = std::find_if(previous.begin(), previous.end(), [&status](const Game &g) { return g.status.application_id == status.application_id; });
            const bool same = before != previous.end() && SameContent(before->status, status);
            Game game;
            if (same) {
                game = *before;
                game.status = status;
                /* No icon while its drive was away and nothing cached: try again now that it is back. */
                if (status.is_connected && !before->status.is_connected && game.icon->tried && game.icon->texture == nullptr) {
                    game.icon = std::make_shared<Icon>();
                }
            } else {
                ++read;
                game.status = status;
                game.name = FormatApplicationId(status.application_id);
                LoadControlData(&game, false);
                game.in_gametdb = gametdb::Find(status.application_id, game.names, &game.gametdb);
                if (before != previous.end()) {
                    g_fresh_icons.push_back(status.application_id);
                }
            }
            /* ns's copy can still be the old one right after the drive brings an update; asked again once the drive is back. */
            if (std::string version; status.is_connected && (!same || !before->status.is_connected) &&
                                     R_SUCCEEDED(usbl::GetGameDisplayVersion(status.application_id, &version)) && !version.empty()) {
                game.display_version = std::move(version);
            }
            if (has_play_records) {
                game.play = QueryPlayStats(status.application_id);
            }
            game.is_favorite = std::find(favorites.begin(), favorites.end(), status.application_id) != favorites.end();
            if (u32 required = 0; has_versions && R_SUCCEEDED(avmGetLaunchRequiredVersion(status.application_id, &required))) {
                game.update_missing = IsBehindRequired(status, required);
            }
            games.push_back(std::move(game));
        }
        *out = std::move(games);

        if (has_versions) {
            avmExit();
        }
        if (has_play_records) {
            pdmqryExit();
        }
        LogLoad(out->size(), read, armTicksToNs(armGetSystemTick()) - start);
        return 0;
    }

    bool HidesRemovedGames() {
        return settings::GetInt("hide_removed_games", 0) != 0;
    }

    bool SetHidesRemovedGames(bool hide) {
        return settings::SetInt("hide_removed_games", hide ? 1 : 0);
    }

    bool IsUpdateMissing(u64 application_id) {
        std::vector<usbl::GameStatus> statuses;
        if (R_FAILED(usbl::ListGames(&statuses))) {
            return false;
        }
        const auto status = std::find_if(statuses.begin(), statuses.end(), [application_id](const usbl::GameStatus &s) { return s.application_id == application_id; });
        if (status == statuses.end() || R_FAILED(avmInitialize())) {
            return false;
        }
        u32 required = 0;
        const bool ok = R_SUCCEEDED(avmGetLaunchRequiredVersion(application_id, &required));
        avmExit();
        return ok && IsBehindRequired(*status, required);
    }

    bool SetFavorite(u64 application_id, bool favorite) {
        sd::IniFile file;
        std::vector<u64> favorites = ReadFavorites(&file);
        /* A newer version's list is left as it is. */
        if (file.version > usbl::formats::Favorites) {
            return false;
        }
        favorites.erase(std::remove(favorites.begin(), favorites.end(), application_id), favorites.end());
        if (favorite) {
            favorites.push_back(application_id);
        }
        return WriteFavorites(favorites);
    }

    bool WriteFavorites(const std::vector<u64> &favorites) {
        sd::IniFile file;
        auto &entries = file.Section(FavoritesSection);
        for (const u64 id : favorites) {
            char key[17];
            std::snprintf(key, sizeof(key), "%016" PRIx64, id);
            entries.emplace_back(key, "1");
        }
        return sd::WriteIni(file, usbl::formats::Favorites, sd::Path(usbl::paths::Favorites));
    }

    bool AreFavoritesFromNewerVersion() {
        sd::IniFile file;
        return sd::ReadIni(&file, sd::Path(usbl::paths::Favorites)) && file.version > usbl::formats::Favorites;
    }

    void SortGames(std::vector<Game> *games, SortMode mode) {
        std::stable_sort(games->begin(), games->end(), [](const Game &a, const Game &b) { return Lowercase(a.name) < Lowercase(b.name); });
        std::stable_sort(games->begin(), games->end(), [mode](const Game &a, const Game &b) {
            if (a.is_favorite != b.is_favorite) {
                return a.is_favorite;
            }
            switch (mode) {
                case SortMode::RecentlyPlayed: return a.play.last_played > b.play.last_played;
                case SortMode::MostPlayed:     return a.play.play_time_ns > b.play.play_time_ns;
                case SortMode::Size:           return a.status.size > b.status.size;
                default:                       return false;
            }
        });
    }

    void FilterGames(std::vector<Game> *games, const std::string &query) {
        if (query.empty()) {
            return;
        }
        const std::string needle = Lowercase(query);
        games->erase(std::remove_if(games->begin(), games->end(), [&](const Game &game) { return Lowercase(game.name).find(needle) == std::string::npos; }), games->end());
    }

    void FilterBy(std::vector<Game> *games, Filter filter, s32 drive) {
        const auto keep = [filter, drive](const Game &game) {
            switch (filter) {
                case Filter::ContinuePlaying: return game.play.last_played != 0;
                case Filter::Favorites:       return game.is_favorite;
                case Filter::Drive:           return game.status.is_connected && game.status.drive == drive;
                case Filter::Xci:             return game.status.source == usbl::GameSource::Xci;
                case Filter::Nsp:             return game.status.source == usbl::GameSource::Nsp;
                case Filter::Installed:       return game.status.source == usbl::GameSource::Installed;
                case Filter::Hidden:          return game.status.is_hidden;
                default:                      return true;
            }
        };
        games->erase(std::remove_if(games->begin(), games->end(), [&](const Game &game) { return !keep(game); }), games->end());
        if (filter == Filter::ContinuePlaying) {
            constexpr size_t Recent = 6;
            std::stable_sort(games->begin(), games->end(), [](const Game &a, const Game &b) { return a.play.last_played > b.play.last_played; });
            if (games->size() > Recent) {
                games->resize(Recent);
            }
        }
    }

    Result LaunchGame(const Game &game) {
        /* ns only launches games it has a record for. */
        if (game.status.is_hidden || !IsAutoRegisterEnabled()) {
            if (const Result rc = usbl::ShowGameForLaunch(game.status.application_id); R_FAILED(rc)) {
                return rc;
            }
        }
        return appletRequestLaunchApplication(game.status.application_id, nullptr);
    }

}
