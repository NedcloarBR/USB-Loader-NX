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
#include <stratosphere.hpp>
#include "../amsmitm_initialization.hpp"
#include "i18n/usbl_i18n.hpp"
#include "nca/usbl_nca_crypto.hpp"
#include "nca/usbl_nca_filesystem.hpp"
#include "content/usbl_content_meta.hpp"
#include "content/usbl_registration.hpp"
#include "usbl_log.hpp"
#include "usbl_perf.hpp"
#include "usbl_module.hpp"
#include <usbl/paths.hpp>
#include "usbl_config.hpp"
#include "usbl_migration.hpp"
#include "usbl_notifications.hpp"
#include "usbl_service.hpp"
#include "usbl_power_state.hpp"
#include "usbl_usb_volume_manager.hpp"
#include "content/usbl_hidden_games.hpp"
#include "content/usbl_known_contents.hpp"
#include "ncm/usbl_ncm_mitm_service.hpp"

namespace ams::mitm::usbl {

    namespace {

        /* IFileSystem paths arrive as pointer buffers; without a receive buffer the server retries the receive forever. */
        struct ServerOptions {
            static constexpr size_t PointerBufferSize   = 0x400;
            static constexpr size_t MaxDomains          = 0;
            static constexpr size_t MaxDomainObjects    = 0;
            static constexpr bool CanDeferInvokeRequest = false;
            static constexpr bool CanManageMitmServers  = false;
        };

        constexpr sm::ServiceName ServiceName = sm::ServiceName::Encode("usbl");
        constexpr size_t          MaxServiceSessions = 4;

        /* Every ExeFS handed to loader occupies a session of its own (three per launch). */
        constexpr size_t NumServers  = 1;
        constexpr size_t NumSessions = MaxServiceSessions + 12;

        sf::hipc::ServerManager<NumServers, ServerOptions, NumSessions> g_server_manager;

        constinit sf::UnmanagedServiceObject<impl::IService, Service> g_service_object;

        /* A long ExeFS read by loader must never stall the Manager's queries. */
        constexpr size_t ExtraServerThreadCount = 3;
        constexpr size_t ServerThreadStackSize  = 32_KB;
        alignas(os::ThreadStackAlignment) constinit u8 g_server_thread_stacks[ExtraServerThreadCount][ServerThreadStackSize];
        constinit os::ThreadType g_server_threads[ExtraServerThreadCount];

        bool IsEnabled() {
            u8 enabled = 0;
            return ams::settings::fwdbg::GetSettingsItemValue(std::addressof(enabled), sizeof(enabled), "usbloadernx", "enable") == sizeof(enabled) && enabled != 0;
        }

        constinit std::atomic<bool> g_started = false;

        void ServerThreadFunction(void *) {
            g_server_manager.LoopProcess();
        }

    }

    void MitmModule::ThreadFunction(void *) {
        /* Before anything waits: ns must not reach ncm ahead of the mitm. */
        DeclareNcmMitm();

        /* Wait until the SD card is mounted. */
        mitm::WaitInitialized();

        if (!IsEnabled()) {
            /* Declared above, so it must be served: it passes everything through. */
            StartNcmMitm(false);
            return;
        }

        InitializeLog();
        perf::Initialize();
        Log("usbloadernx starting (build " __DATE__ " " __TIME__ ")");

        nca::InitializeCrypto();
        nca::InitializeFileSystem();
        content::InitializeContentMetaReader();
        Log("nca crypto ready");

        MigrateLegacyFiles();
        LoadConfig();
        /* The usb folder homebrew see is virtual (fs_mitm lists it while a drive is plugged in); versions up to 1.1 created it
         * empty on the SD card. Removed only when empty: anything put in it stays. */
        {
            char path[ams::fs::EntryNameLengthMax + 1];
            util::SNPrintf(path, sizeof(path), "%s:%s", ams::fs::impl::SdCardFileSystemMountName, ::usbl::paths::HomebrewUsbDir);
            R_DISCARD(ams::fs::DeleteDirectory(path));
        }
        {
            char language[sizeof(::usbl::protocol::Language::locale)];
            GetLanguage(language, sizeof(language));
            i18n::Initialize(language);
        }
        InitializeNotifications();
        LoadKnownContents();
        LoadHiddenGames();
        /* ns asks about the known contents as soon as it starts: they are loaded by now, the drives are not needed. */
        StartNcmMitm(true);
        Log("ncm mitm ready");

        StartPowerStateMonitor();
        StartUsbVolumeManager();
        content::StartLaunchWatch();
        content::StartHomeRefreshThread();

        R_ABORT_UNLESS(g_server_manager.RegisterObjectForServer(g_service_object.GetShared(), ServiceName, MaxServiceSessions));
        Log("service usbl registered");
        g_started = true;
        perf::LogHeap("at start");

        for (size_t i = 0; i < ExtraServerThreadCount; ++i) {
            R_ABORT_UNLESS(os::CreateThread(g_server_threads + i, ServerThreadFunction, nullptr, g_server_thread_stacks[i], ServerThreadStackSize, AMS_GET_SYSTEM_THREAD_PRIORITY(mitm_usbl, IpcServer)));
            os::SetThreadNamePointer(g_server_threads + i, AMS_GET_SYSTEM_THREAD_NAME(mitm_usbl, IpcServer));
            os::StartThread(g_server_threads + i);
        }

        g_server_manager.LoopProcess();
    }

    bool IsStarted() {
        return g_started;
    }

}
