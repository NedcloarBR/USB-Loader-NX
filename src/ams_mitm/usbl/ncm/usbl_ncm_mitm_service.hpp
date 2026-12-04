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
#include "../content/usbl_known_contents.hpp"
#include "usbl_ncm_shim.h"

/* The SD card's content storage as ns (and every other client of ncm) sees it: the games' contents on a USB drive exist
 * there although no file does. Only the commands that look a content up are answered here, and only for contents of
 * USB Loader NX with no real file on the SD card; everything else goes to ncm as it came. */
#define AMS_USBL_CONTENT_STORAGE_INTERFACE_INFO(C, H)                                                                                                                                                              \
    AMS_SF_METHOD_INFO(C, H,  6, Result, Delete,                              (ncm::ContentId content_id),                                                     (content_id))                                       \
    AMS_SF_METHOD_INFO(C, H,  7, Result, Has,                                 (sf::Out<bool> out, ncm::ContentId content_id),                                  (out, content_id))                                  \
    AMS_SF_METHOD_INFO(C, H, 14, Result, GetSizeFromContentId,                (sf::Out<s64> out_size, ncm::ContentId content_id),                              (out_size, content_id))                             \
    AMS_SF_METHOD_INFO(C, H, 18, Result, ReadContentIdFile,                   (const sf::OutBuffer &buf, ncm::ContentId content_id, s64 offset),               (buf, content_id, offset),          hos::Version_2_0_0)                      \
    AMS_SF_METHOD_INFO(C, H, 20, Result, GetRightsIdFromContentIdDeprecated2, (sf::Out<ncm::RightsId> out_rights_id, ncm::ContentId content_id),               (out_rights_id, content_id),        hos::Version_3_0_0, hos::Version_15_0_1) \
    AMS_SF_METHOD_INFO(C, H, 20, Result, GetRightsIdFromContentId,            (sf::Out<ncm::RightsId> out_rights_id, ncm::ContentId content_id, fs::ContentAttributes attr), (out_rights_id, content_id, attr), hos::Version_16_0_0)                 \
    AMS_SF_METHOD_INFO(C, H, 30, Result, GetProgramId,                        (sf::Out<ncm::ProgramId> out, ncm::ContentId content_id, fs::ContentAttributes attr), (out, content_id, attr),  hos::Version_17_0_0)

/* A mitm interface, so what is not handled here (and what is handed back with ResultShouldForwardToSession) goes to ncm. */
AMS_SF_DEFINE_MITM_INTERFACE(ams::mitm::usbl::impl, IUsblContentStorage, AMS_USBL_CONTENT_STORAGE_INTERFACE_INFO, 0x5B1C0A11)

/* The storage goes out as a plain session handle, which is what an object is on a session without domains (ncm has
 * none): returned as an object, it would become a session with no way to ncm, and every other command would fail. */
#define AMS_USBL_NCM_MITM_INTERFACE_INFO(C, H) \
    AMS_SF_METHOD_INFO(C, H, 4, Result, OpenContentStorage, (sf::OutMoveHandle out, ncm::StorageId storage_id), (out, storage_id))

AMS_SF_DEFINE_MITM_INTERFACE(ams::mitm::usbl::impl, INcmMitmInterface, AMS_USBL_NCM_MITM_INTERFACE_INFO, 0x5B1C0A12)

namespace ams::mitm::usbl {

    /* m_forward_service is ncm's own SD card storage: the mitm session forwards to it and closes it. */
    class UsblContentStorage : public sf::MitmServiceImplBase {
        public:
            using MitmServiceImplBase::MitmServiceImplBase;
        private:
            /* Whether ncm has a file for the content on the SD card. */
            Result HasFile(bool *out, ncm::ContentId content_id);
            /* The content when it is ours and the SD card has no file of its own for it (that one always wins). */
            bool FindServed(KnownContent *out, ncm::ContentId content_id);
        public:
            Result Delete(ncm::ContentId content_id);
            Result Has(sf::Out<bool> out, ncm::ContentId content_id);
            Result GetSizeFromContentId(sf::Out<s64> out_size, ncm::ContentId content_id);
            Result ReadContentIdFile(const sf::OutBuffer &buf, ncm::ContentId content_id, s64 offset);
            Result GetRightsIdFromContentIdDeprecated2(sf::Out<ncm::RightsId> out_rights_id, ncm::ContentId content_id);
            Result GetRightsIdFromContentId(sf::Out<ncm::RightsId> out_rights_id, ncm::ContentId content_id, fs::ContentAttributes attr);
            Result GetProgramId(sf::Out<ncm::ProgramId> out, ncm::ContentId content_id, fs::ContentAttributes attr);
    };
    static_assert(impl::IsIUsblContentStorage<UsblContentStorage>);

    class NcmMitmService : public sf::MitmServiceImplBase {
        public:
            using MitmServiceImplBase::MitmServiceImplBase;
        public:
            /* Every client but ams.mitm itself (the module registers games with ncm, and those calls must reach it), and
             * nobody while USB Loader NX is disabled. */
            static bool ShouldMitm(const sm::MitmProcessInfo &client_info);
        public:
            Result OpenContentStorage(sf::OutMoveHandle out, ncm::StorageId storage_id);
    };
    static_assert(impl::IsINcmMitmInterface<NcmMitmService>);

    /* At ams.mitm's start, before anything waits: sm holds back whoever opens ncm until StartNcmMitm serves it, so ns
     * cannot reach ncm before the mitm is there. */
    void DeclareNcmMitm();
    /* Serves the mitm on threads of its own. Must run once DeclareNcmMitm did, also with USB Loader NX disabled (then
     * nothing is intercepted), or the clients sm holds back would wait forever. */
    void StartNcmMitm(bool enabled);

}
