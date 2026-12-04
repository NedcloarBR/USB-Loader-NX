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
#include "usbl_ncm_mitm_service.hpp"
#include "../usbl_content_api.hpp"
#include "../usbl_log.hpp"

namespace ams::mitm::usbl {

    namespace {

        constexpr sm::ServiceName NcmServiceName = sm::ServiceName::Encode("ncm");

        struct ServerOptions {
            /* At least ncm's own (0x400): a mitm session takes the real service's, and aborts on a smaller one. */
            static constexpr size_t PointerBufferSize   = 0x400;
            static constexpr size_t MaxDomains          = sf::hipc::DefaultServerManagerOptions::MaxDomains;
            static constexpr size_t MaxDomainObjects    = sf::hipc::DefaultServerManagerOptions::MaxDomainObjects;
            static constexpr bool CanDeferInvokeRequest = sf::hipc::DefaultServerManagerOptions::CanDeferInvokeRequest;
            static constexpr bool CanManageMitmServers  = true;
        };

        /* As many as ncm itself takes: one per client, plus the SD card storages opened through the mitm. */
        constexpr size_t MaxSessions = 32;

        class ServerManager final : public sf::hipc::ServerManager<1, ServerOptions, MaxSessions> {
            private:
                virtual Result OnNeedsToAccept(int port_index, Server *server) override;
        };

        ServerManager g_server_manager;

        Result ServerManager::OnNeedsToAccept(int port_index, Server *server) {
            AMS_UNUSED(port_index);
            std::shared_ptr<::Service> fsrv;
            sm::MitmProcessInfo client_info;
            server->AcknowledgeMitmSession(std::addressof(fsrv), std::addressof(client_info));
            R_RETURN(this->AcceptMitmImpl(server, sf::CreateSharedObjectEmplaced<impl::INcmMitmInterface, NcmMitmService>(decltype(fsrv)(fsrv), client_info), fsrv));
        }

        /* A content read from a drive is slow: the other threads keep answering Has for ns meanwhile. */
        constexpr size_t ServerThreadCount     = 2;
        constexpr size_t ServerThreadStackSize = 32_KB;
        alignas(os::ThreadStackAlignment) constinit u8 g_server_thread_stacks[ServerThreadCount][ServerThreadStackSize];
        constinit os::ThreadType g_server_threads[ServerThreadCount];

        constinit std::atomic<bool> g_enabled = false;
        /* DeclareNcmMitm runs before the log can be written: its result is logged once the mitm starts. */
        constinit Result g_declare_result = ResultSuccess();

        void ServerThreadFunction(void *) {
            g_server_manager.LoopProcess();
        }

        const ::NcmContentId *ToNcm(const ncm::ContentId &content_id) {
            static_assert(sizeof(::NcmContentId) == sizeof(ncm::ContentId));
            return reinterpret_cast<const ::NcmContentId *>(std::addressof(content_id));
        }

    }

    bool NcmMitmService::ShouldMitm(const sm::MitmProcessInfo &client_info) {
        return g_enabled && client_info.program_id != ncm::AtmosphereProgramId::Mitm;
    }

    Result NcmMitmService::OpenContentStorage(sf::OutMoveHandle out, ncm::StorageId storage_id) {
        /* The games are registered in the SD card's database: the other storages are left to ncm. */
        R_UNLESS(storage_id == ncm::StorageId::SdCard, sm::mitm::ResultShouldForwardToSession());

        /* ncm's own storage becomes the forward service of a mitm session: commands not handled (and those handed back
         * with ResultShouldForwardToSession) reach it as they came. */
        std::shared_ptr<::Service> forward = sf::hipc::ServerSession::CreateForwardService();
        ::NcmContentStorage storage;
        if (const Result result = ::usblNcmOpenContentStorageFwd(m_forward_service.get(), std::addressof(storage), static_cast<u8>(storage_id)); R_FAILED(result)) {
            Log("ncm mitm: opening the SD card storage in ncm failed: 2%03d-%04d", result.GetModule(), result.GetDescription());
            R_RETURN(result);
        }
        *forward = storage.s;

        os::NativeHandle server_handle, client_handle;
        R_TRY(sf::hipc::CreateSession(std::addressof(server_handle), std::addressof(client_handle)));
        auto object = sf::CreateSharedObjectEmplaced<impl::IUsblContentStorage, UsblContentStorage>(std::shared_ptr<::Service>(forward), m_client_info);
        if (const Result result = g_server_manager.RegisterMitmSession(server_handle, sf::cmif::ServiceObjectHolder(std::move(object)), std::move(forward)); R_FAILED(result)) {
            os::CloseNativeHandle(server_handle);
            os::CloseNativeHandle(client_handle);
            Log("ncm mitm: registering the SD card storage session failed: 2%03d-%04d", result.GetModule(), result.GetDescription());
            R_RETURN(result);
        }

        out.SetValue(client_handle, false);
        R_SUCCEED();
    }

    Result UsblContentStorage::HasFile(bool *out, ncm::ContentId content_id) {
        ::NcmContentStorage storage = { .s = *m_forward_service };
        R_RETURN(::ncmContentStorageHas(std::addressof(storage), out, ToNcm(content_id)));
    }

    bool UsblContentStorage::FindServed(KnownContent *out, ncm::ContentId content_id) {
        if (!FindKnownContent(out, content_id)) {
            return false;
        }
        /* The same content installed afterwards has a file: ncm answers for it. */
        bool has_file = false;
        return R_SUCCEEDED(this->HasFile(std::addressof(has_file), content_id)) && !has_file;
    }

    Result UsblContentStorage::Delete(ncm::ContentId content_id) {
        /* Deleting a content that only exists on the drive forgets it, so an installer replacing it can register a file. */
        if (KnownContent known; this->FindServed(std::addressof(known), content_id)) {
            ForgetKnownContent(content_id);
            Log("ncm: %s deleted, forgotten", ncm::GetContentIdString(content_id).data);
            R_SUCCEED();
        }
        R_THROW(sm::mitm::ResultShouldForwardToSession());
    }

    Result UsblContentStorage::Has(sf::Out<bool> out, ncm::ContentId content_id) {
        bool has = false;
        if (const Result result = this->HasFile(std::addressof(has), content_id); R_FAILED(result)) {
            Log("ncm mitm: Has %s: ncm failed 2%03d-%04d", ncm::GetContentIdString(content_id).data, result.GetModule(), result.GetDescription());
            R_RETURN(result);
        }
        /* Known contents exist even while their drive is unplugged, so ns never sees the game as damaged. */
        if (KnownContent known; !has) {
            has = FindKnownContent(std::addressof(known), content_id);
        }
        out.SetValue(has);
        R_SUCCEED();
    }

    Result UsblContentStorage::GetSizeFromContentId(sf::Out<s64> out_size, ncm::ContentId content_id) {
        KnownContent known;
        R_UNLESS(this->FindServed(std::addressof(known), content_id), sm::mitm::ResultShouldForwardToSession());
        out_size.SetValue(known.size);
        R_SUCCEED();
    }

    Result UsblContentStorage::ReadContentIdFile(const sf::OutBuffer &buf, ncm::ContentId content_id, s64 offset) {
        KnownContent known;
        R_UNLESS(this->FindServed(std::addressof(known), content_id), sm::mitm::ResultShouldForwardToSession());
        R_UNLESS(offset >= 0, ncm::ResultInvalidOffset());

        const Result result = ReadServedContent(content_id, offset, buf.GetPointer(), buf.GetSize());
        if (R_FAILED(result)) {
            Log("ncm: read of %s at 0x%" PRIx64 " (0x%zx bytes) failed: 2%03d-%04d", ncm::GetContentIdString(content_id).data, offset, buf.GetSize(), result.GetModule(), result.GetDescription());
        }
        R_RETURN(result);
    }

    Result UsblContentStorage::GetRightsIdFromContentIdDeprecated2(sf::Out<ncm::RightsId> out_rights_id, ncm::ContentId content_id) {
        /* Gamecard content has no rights id; eShop content carries its own. */
        KnownContent known;
        R_UNLESS(this->FindServed(std::addressof(known), content_id), sm::mitm::ResultShouldForwardToSession());
        out_rights_id.SetValue(ncm::RightsId{ .id = known.rights_id, .key_generation = known.key_generation, .reserved = {} });
        R_SUCCEED();
    }

    Result UsblContentStorage::GetRightsIdFromContentId(sf::Out<ncm::RightsId> out_rights_id, ncm::ContentId content_id, fs::ContentAttributes attr) {
        AMS_UNUSED(attr);
        R_RETURN(this->GetRightsIdFromContentIdDeprecated2(out_rights_id, content_id));
    }

    Result UsblContentStorage::GetProgramId(sf::Out<ncm::ProgramId> out, ncm::ContentId content_id, fs::ContentAttributes attr) {
        /* ncm would read the NCA header at the content's path on the SD card, where there is no file. */
        AMS_UNUSED(attr);
        KnownContent known;
        R_UNLESS(this->FindServed(std::addressof(known), content_id), sm::mitm::ResultShouldForwardToSession());
        out.SetValue(known.program_id);
        R_SUCCEED();
    }

    void DeclareNcmMitm() {
        /* Without it ns may open ncm first and never be intercepted; a failure only brings that race back. */
        g_declare_result = sm::mitm::DeclareFutureMitm(NcmServiceName);
    }

    void StartNcmMitm(bool enabled) {
        g_enabled = enabled;
        if (enabled && R_FAILED(g_declare_result)) {
            Log("ncm mitm: not declared early (ns may reach ncm first): 2%03d-%04d", g_declare_result.GetModule(), g_declare_result.GetDescription());
        }
        R_ABORT_UNLESS((g_server_manager.RegisterMitmServer<NcmMitmService>(0, NcmServiceName)));
        for (size_t i = 0; i < ServerThreadCount; ++i) {
            R_ABORT_UNLESS(os::CreateThread(g_server_threads + i, ServerThreadFunction, nullptr, g_server_thread_stacks[i], ServerThreadStackSize, AMS_GET_SYSTEM_THREAD_PRIORITY(mitm_usbl, IpcServer)));
            os::SetThreadNamePointer(g_server_threads + i, AMS_GET_SYSTEM_THREAD_NAME(mitm_usbl, IpcServer));
            os::StartThread(g_server_threads + i);
        }
    }

}
