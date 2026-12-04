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
#pragma once
#include <stratosphere.hpp>
#include "usbl_config.hpp"
#include "usbl_usb_volume_manager.hpp"
#include "content/usbl_registration.hpp"

/* "usbl": used by loader and the Manager; fs_mitm and the ncm mitm call usbl_content_api.hpp directly. Command ids 1-5, 7
 * and 8 are retired (4, 5 and 8 served the ncm hook that the ncm mitm replaced in 1.4). */
#define AMS_USBL_I_SERVICE_INTERFACE_INFO(C, H)                                                                                                                                                                  \
    AMS_SF_METHOD_INFO(C, H, 0, Result, IsServedProgram,         (sf::Out<bool> out, ncm::ProgramId program_id),                                                           (out, program_id))                         \
    AMS_SF_METHOD_INFO(C, H, 6, Result, OpenCodeFileSystem,      (sf::Out<sf::SharedPointer<fssrv::sf::IFileSystem>> out, const sf::OutBuffer &out_verification_data, ncm::ProgramId program_id), (out, out_verification_data, program_id)) \
    AMS_SF_METHOD_INFO(C, H, 9, Result, ReloadConfig,            (),                                                                                                        ())                 \
    AMS_SF_METHOD_INFO(C, H, 10, Result, GetConfigValue,         (sf::Out<ams::mitm::usbl::ConfigValue> out, u8 key),                                                       (out, key))       \
    AMS_SF_METHOD_INFO(C, H, 11, Result, SetConfigValue,         (const ::usbl::protocol::SetConfigValueInput &input),                                                      (input))          \
    AMS_SF_METHOD_INFO(C, H, 12, Result, ListDrives,             (sf::Out<s32> out_count, const sf::OutArray<ams::mitm::usbl::DriveStatus> &out),                           (out_count, out)) \
    AMS_SF_METHOD_INFO(C, H, 13, Result, ListGames,              (sf::Out<s32> out_count, const sf::OutArray<ams::mitm::usbl::content::GameStatus> &out),                       (out_count, out)) \
    AMS_SF_METHOD_INFO(C, H, 14, Result, SetGameHidden,          (const ::usbl::protocol::SetGameHiddenInput &input),                                                       (input))          \
    AMS_SF_METHOD_INFO(C, H, 15, Result, ShowGameForLaunch,      (ncm::ApplicationId application_id),                                                                       (application_id)) \
    AMS_SF_METHOD_INFO(C, H, 16, Result, ApplyHomeVisibility,    (),                                                                                                        ())               \
    AMS_SF_METHOD_INFO(C, H, 17, Result, GetGameIcon,            (sf::Out<u32> out_size, const sf::OutBuffer &out, ncm::ApplicationId application_id),                      (out_size, out, application_id)) \
    AMS_SF_METHOD_INFO(C, H, 18, Result, GetGameDisplayVersion,  (sf::Out<::usbl::protocol::DisplayVersion> out, ncm::ApplicationId application_id),                       (out, application_id)) \
    AMS_SF_METHOD_INFO(C, H, 19, Result, FinishHomeRefresh,      (),                                                                                                        ())               \
    AMS_SF_METHOD_INFO(C, H, 20, Result, GetVersion,             (sf::Out<::usbl::protocol::VersionInfo> out),                                                              (out))               \
    AMS_SF_METHOD_INFO(C, H, 21, Result, GetLanguage,            (sf::Out<::usbl::protocol::Language> out),                                                                 (out))               \
    AMS_SF_METHOD_INFO(C, H, 22, Result, SetLanguage,            (const ::usbl::protocol::SetLanguageInput &input),                                                         (input))             \
    AMS_SF_METHOD_INFO(C, H, 23, Result, ListLeftOutFiles,       (sf::Out<s32> out_count, const sf::OutArray<::usbl::protocol::LeftOutFile> &out),                          (out_count, out))  \
    AMS_SF_METHOD_INFO(C, H, 24, Result, GetGameArtKinds,        (sf::Out<u8> out, ncm::ApplicationId application_id),                                                      (out, application_id)) \
    AMS_SF_METHOD_INFO(C, H, 25, Result, GetGameArt,             (sf::Out<u32> out_size, const sf::OutBuffer &out, const ::usbl::protocol::GameArtInput &input),            (out_size, out, input))

AMS_SF_DEFINE_INTERFACE(ams::mitm::usbl::impl, IService, AMS_USBL_I_SERVICE_INTERFACE_INFO, 0x00000000)

namespace ams::mitm::usbl {

    class Service {
        public:
            Result IsServedProgram(sf::Out<bool> out, ncm::ProgramId program_id);
            Result OpenCodeFileSystem(sf::Out<sf::SharedPointer<fssrv::sf::IFileSystem>> out, const sf::OutBuffer &out_verification_data, ncm::ProgramId program_id);
            /* For the Manager: config.ini was rewritten, and the effective value of each option with where it comes from. */
            Result ReloadConfig();
            Result GetConfigValue(sf::Out<ConfigValue> out, u8 key);
            Result SetConfigValue(const ::usbl::protocol::SetConfigValueInput &input);
            Result ListDrives(sf::Out<s32> out_count, const sf::OutArray<DriveStatus> &out);
            Result ListGames(sf::Out<s32> out_count, const sf::OutArray<content::GameStatus> &out);
            Result SetGameHidden(const ::usbl::protocol::SetGameHiddenInput &input);
            Result ShowGameForLaunch(ncm::ApplicationId application_id);
            Result FinishHomeRefresh();
            Result ApplyHomeVisibility();
            Result GetGameIcon(sf::Out<u32> out_size, const sf::OutBuffer &out, ncm::ApplicationId application_id);
            Result GetGameDisplayVersion(sf::Out<::usbl::protocol::DisplayVersion> out, ncm::ApplicationId application_id);
            /* The protocol version the Manager checks before writing anything, and files left untouched for a newer version. */
            Result GetVersion(sf::Out<::usbl::protocol::VersionInfo> out);
            /* 1.1: config.ini `language`; setting it switches the notifications' language at once. */
            Result GetLanguage(sf::Out<::usbl::protocol::Language> out);
            Result SetLanguage(const ::usbl::protocol::SetLanguageInput &input);
            /* 1.2: the dumps and folders the indexing left out, and why. */
            Result ListLeftOutFiles(sf::Out<s32> out_count, const sf::OutArray<::usbl::protocol::LeftOutFile> &out);
            /* 1.4: the art the Desktop Manager put on the game's drive. */
            Result GetGameArtKinds(sf::Out<u8> out, ncm::ApplicationId application_id);
            Result GetGameArt(sf::Out<u32> out_size, const sf::OutBuffer &out, const ::usbl::protocol::GameArtInput &input);
    };
    static_assert(impl::IsIService<Service>);

}
