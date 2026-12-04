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
#include <strings.hpp>
#include <unordered_map>
#include <array>
#include <cstdio>
#include <cstring>
#include <json.hpp>

namespace strings {

    namespace {

        constexpr const char *Keys[] = {
            "App.Title",
            "App.ServiceUnavailable",
            "Library.NoGames",
            "Library.NoDrives",
            "Library.FreeOf",
            "Count.GameOne", "Count.GameMany",
            "Count.UpdateOne", "Count.UpdateMany",
            "Count.AddOnOne", "Count.AddOnMany",
            "Count.DriveOne", "Count.DriveMany",
            "Game.OnDrive",
            "Game.Disconnected",
            "Game.Hidden",
            "Game.PlugInDrive",
            "Game.SolidGame",
            "Game.SolidGameHelp",
            "Game.SolidGameHint",
            "Game.SolidFormat",
            "Game.SourceInstalled",
            "Game.Version",
            "Game.Contiguous",
            "Game.FragmentedParts",
            "Game.HeavilyFragmented",
            "Game.PartsElsewhere",
            "Game.Launch",
            "Game.HideFromHome",
            "Game.ShowOnHome",
            "Common.Back",
            "Common.Ok",
            "Drives.Title",
            "Drives.NoGamesFolder",
            "Drives.Unreadable",
            "Drives.Reading",
            "Drives.CountingSpace",
            "Drives.NoGames",
            "Drives.HomebrewPath",
            "Drives.AlmostFull",
            "Drives.Total",
            "Settings.Title",
            "Settings.SectionHome",
            "Settings.SectionManager",
            "Settings.SectionAbout",
            "Settings.AutoRegister", "Settings.AutoRegisterHelp",
            "Settings.HideWhenRemoved", "Settings.HideWhenRemovedHelp",
            "Settings.Badge", "Settings.BadgeHelp",
            "Settings.Notifications", "Settings.NotificationsHelp",
            "Settings.HomebrewAccess", "Settings.HomebrewAccessHelp",
            "Settings.NeedsNewerModule",
            "Settings.NeedsAutoRegister",
            "Settings.Sounds", "Settings.SoundsHelp",
            "Hints.Toggle",
            "Hints.Select",
            "Hints.Back",
            "About.Version",
            "About.Summary",
            "About.License",
            "Errors.LaunchFailed",
            "Errors.UpdateRequired",
            "Errors.ActionFailed",
            "Game.PlayTimeHours",
            "Game.PlayTimeMinutes",
            "Game.NeverPlayed",
            "Game.LastPlayed",
            "Sort.Name",
            "Sort.RecentlyPlayed",
            "Sort.MostPlayed",
            "Sort.Size",
            "Library.Search",
            "Library.SearchHeader",
            "Library.NoMatch",
            "Format.Date",
            "Settings.Theme",
            "Settings.ThemeHelp",
            "Settings.ThemeDefault",
            "Settings.Music",
            "Settings.MusicHelp",
            "Settings.MusicUnavailable",
            "Library.GameOf",
            "Library.DrivesFree",
            "Game.RowVersion",
            "Game.RowUpdate",
            "Game.RowAddOns",
            "Game.RowSize",
            "Game.RowFile",
            "Game.RowPlayTime",
            "Game.UpdateNone",
            "Game.UpdateInstalled",
            "Hints.Drives",
            "Hints.Settings",
            "Hints.Exit",
            "Hints.Favorite",
            "Hints.Unfavorite",
            "Hints.SwitchGame",
            "Hints.ClearSearch",
            "Settings.SectionHomeHelp",
            "Settings.SectionManagerHelp",
            "Game.UpdateMissing",
            "Game.UpdateMissingHelp",
            "Game.UpdateMissingRow",
            "Game.UpdateMissingBadge",
            "Game.Details",
            "Settings.ThemeInUse",
            "Hints.Apply",
            "Settings.MusicVolume",
            "Settings.MusicVolumeHelp",
            "Game.UpdateElsewhereRow",
            "Game.PartsElsewhereBadge",
            "Game.PartsElsewhereHelp",
            "System.NotOurAtmosphereTitle",
            "System.NotOurAtmosphere",
            "System.DisabledTitle",
            "System.Disabled",
            "System.DisabledRestart",
            "System.EnableAndRestart",
            "System.Restart",
            "System.EnableFailed",
            "System.NotStartedTitle",
            "System.NotStarted",
            "System.VersionMismatchTitle",
            "System.ModuleTooOld",
            "System.ModuleOlder",
            "System.ModuleNewer",
            "System.NewerConfigTitle",
            "System.NewerConfig",
            "System.NewerData",
            "System.NewerManager",
            "System.WriteAnyway",
            "Common.Close",
            "Settings.ThemeFromNewerVersion",
            "Settings.Language",
            "Settings.LanguageHelp",
            "Settings.LanguageSystem",
            "Drives.LeftOutSolidTitle",
            "Drives.LeftOutSolidHelp",
            "Drives.LeftOutInstalledSdTitle",
            "Drives.LeftOutInstalledSdHelp",
            "Drives.LeftOutInstalledConsoleTitle",
            "Drives.LeftOutInstalledConsoleHelp",
            "Drives.LeftOutTooDeepTitle",
            "Drives.LeftOutTooDeepHelp",
            "Drives.LeftOutPathTooLongTitle",
            "Drives.LeftOutPathTooLongHelp",
            "Drives.LeftOutTooManyEntriesTitle",
            "Drives.LeftOutTooManyEntriesHelp",
            "Drives.LeftOutIndexFullTitle",
            "Drives.LeftOutIndexFullHelp",
            "Drives.DiagnosticsCount",
            "Drives.DiagnosticsScroll",
            "Settings.SectionDiagnostics",
            "Settings.SectionDiagnosticsHelp",
            "Settings.DiagnosticsNone",
            "Settings.DiagnosticsNeedsNewerModule",
            "Settings.ThemeBy",
            "Settings.ThemeVersion",
            "Settings.ThemeFeatureAnimated",
            "Settings.ThemeFeatureBackground",
            "Settings.ThemeFeatureMusic",
            "Settings.ThemeFeatureFont",
            "Settings.ThemeFeatureSounds",
            "Settings.ThemeFeatureLayout",
            "Settings.ThemeFeatureImages",
            "Settings.ThemeFeatureColors",
            "Settings.SettingBackdrop",
            "Settings.SettingBackdropHelp",
            "Settings.SettingShelves",
            "Settings.SettingShelvesHelp",
            "Settings.ShelvesByFolder",
            "Settings.ShelvesByGenre",
            "Settings.HideRemovedOff",
            "Settings.HideRemovedHome",
            "Settings.HideRemovedManager",
            "Settings.HideRemovedBoth",
            "Settings.SettingArt",
            "Settings.SettingArtHelp",
            "Settings.SettingArtStatus",
            "Settings.SettingArtStatusHelp",
            "Settings.SettingDebug",
            "Settings.SettingDebugHelp",
            "Settings.RestartTitle",
            "Settings.RestartText",
            "Settings.RestartNow",
            "Settings.RestartLater",
            "Settings.SettingArtUnavailable",
            "Settings.ArtStatusRunning",
            "Settings.AboutCredits",
            "Settings.AboutCreditAtmosphere",
            "Settings.AboutCreditUsbLoaderGx",
            "Settings.AboutCreditDevkitPro",
            "Settings.AboutCreditPlutonium",
            "Settings.AboutCreditFatFs",
            "Settings.AboutCreditStb",
            "Settings.AboutCreditGameTdb",
            "Settings.AboutCreditUltrahand",
            "Settings.ArtCount",
            "Settings.ArtMissingTitle",
            "Settings.ArtReasonNotOnGameTdb",
            "Settings.ArtReasonNotOnServer",
            "Settings.ArtReasonNoInternet",
            "Settings.ArtReasonFailed",
            "Settings.ArtMissingMore",
            "Settings.ArtAllHave",
            "Settings.ArtDownloadMissing",
            "Settings.ArtDelete",
            "Library.ViewCarousel",
            "Library.ViewGrid",
            "Library.ViewCovers",
            "Library.ViewBoxes",
            "Library.ViewShelves",
            "Library.ShelfRoot",
            "Library.ShelfInstalled",
            "Library.ShelfGames",
            "Library.ShelfOneGame",
            "Library.HintFlipCover",
            "Library.TabStats",
            "Library.HintDriveGames",
            "Library.StatsSummary",
            "Library.StatsMostPlayed",
            "Library.StatsLargest",
            "Library.StatsNonePlayed",
            "Library.FilterAll",
            "Library.FilterContinue",
            "Library.FilterFavorites",
            "Library.FilterInstalled",
            "Library.FilterHidden",
            "Library.NoGamesInFilter",
            "Library.ViewList",
            "Library.ListColumnGame",
            "Library.ListColumnDrive",
            "Library.ShelfNoGenre",
            "Library.PlayersOne",
            "Library.PlayersMany",
            "Library.ModeTv",
            "Library.ModeHandheld",
            "Library.ModeTabletop",
        };
        static_assert(std::size(Keys) == static_cast<size_t>(Id::Count));

        constexpr const char DefaultLocale[] = "en-US";
        constexpr const char DecimalSeparatorKey[] = "Format.DecimalSeparator";

        /* set:sys gives the language as its code ("pt-BR", "en-US", "ja"...). */
        std::string GetConsoleLocale() {
            u64 language_code = 0;
            if (R_FAILED(setInitialize())) {
                return DefaultLocale;
            }
            const bool ok = R_SUCCEEDED(setGetSystemLanguage(&language_code));
            setExit();
            if (!ok) {
                return DefaultLocale;
            }
            char code[sizeof(language_code) + 1] = {};
            std::memcpy(code, &language_code, sizeof(language_code));
            return code;
        }

        std::array<std::string, static_cast<size_t>(Id::Count)> g_strings;
        std::string g_decimal_separator = ".";
        constexpr char GenrePrefix[] = "Genres.";
        std::unordered_map<std::string, std::string> g_genres;

    }

    void Initialize(const std::string &chosen_locale) {
        /* Each file is merged whole or not at all, so a broken translation cannot leave half its keys. */
        json::Table table;
        json::ReadFlatFile(&table, std::string("romfs:/i18n/") + DefaultLocale + ".json");

        /* The console's language, else its language family ("pt" falls back to pt-BR, the one we ship). */
        const std::string locale = chosen_locale.empty() ? GetConsoleLocale() : chosen_locale;
        if (locale != DefaultLocale && !json::ReadFlatFile(&table, "romfs:/i18n/" + locale + ".json") && locale.rfind("pt", 0) == 0) {
            json::ReadFlatFile(&table, "romfs:/i18n/pt-BR.json");
        }

        for (size_t i = 0; i < g_strings.size(); ++i) {
            const auto found = table.find(Keys[i]);
            g_strings[i] = found != table.end() ? found->second : Keys[i];
        }
        if (const auto found = table.find(DecimalSeparatorKey); found != table.end()) {
            g_decimal_separator = found->second;
        }
        g_genres.clear();
        for (const auto &[key, value] : table) {
            if (key.rfind(GenrePrefix, 0) == 0) {
                g_genres[key.substr(sizeof(GenrePrefix) - 1)] = value;
            }
        }
    }

    const std::string &Get(Id id) {
        return g_strings[static_cast<size_t>(id)];
    }

    std::string Format(Id id, std::initializer_list<Argument> args) {
        std::string text = Get(id);
        for (const auto &[name, value] : args) {
            const std::string placeholder = "{{" + std::string(name) + "}}";
            for (size_t pos = text.find(placeholder); pos != std::string::npos; pos = text.find(placeholder, pos + value.size())) {
                text.replace(pos, placeholder.size(), value);
            }
        }
        return text;
    }

    std::string Count(u64 count, Id one, Id many) {
        return Format(count == 1 ? one : many, { { "COUNT", std::to_string(count) } });
    }

    std::string Genre(const std::string &name) {
        if (const auto found = g_genres.find(name); found != g_genres.end()) {
            return found->second;
        }
        std::string text = name;
        if (!text.empty() && text[0] >= 'a' && text[0] <= 'z') {
            text[0] = static_cast<char>(text[0] - 'a' + 'A');
        }
        return text;
    }

    std::string Size(u64 bytes) {
        constexpr double MiB = 1024.0 * 1024.0, GiB = 1024.0 * MiB;
        char text[32];
        if (bytes < static_cast<u64>(GiB)) {
            std::snprintf(text, sizeof(text), "%.0f MB", static_cast<double>(bytes) / MiB);
        } else {
            std::snprintf(text, sizeof(text), "%.1f GB", static_cast<double>(bytes) / GiB);
        }
        std::string size = text;
        if (const auto dot = size.find('.'); dot != std::string::npos) {
            size.replace(dot, 1, g_decimal_separator);
        }
        return size;
    }

}
