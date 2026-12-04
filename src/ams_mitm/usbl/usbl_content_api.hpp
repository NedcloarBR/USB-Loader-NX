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
#include "usbl_content_source.hpp"
#include <usbl/protocol.hpp>

namespace ams::mitm::usbl {

    /* In-process API for fs_mitm. Titles indexed at any time are "served" (from usbl_known_contents); opening their
     * content without the drive plugged in fails with ResultDriveNotConnected. Nothing is served while disabled. */
    struct ServedContent {
        ncm::ContentId content_id;
        ncm::ProgramId program_id;
        ams::fs::RightsId rights_id;
        u8 key_generation;
        ContentSource source;
        bool is_compressed;
    };

    bool FindServedContent(ServedContent *out, ncm::ContentId content_id);
    bool FindServedProgramContent(ServedContent *out, ncm::ProgramId program_id, fssystem::NcaHeader::ContentType content_type);
    bool IsServedProgram(ncm::ProgramId program_id);
    /* Where the game itself comes from, for its icon's badge: the Control content may be its update's (an NSP next to an XCI). */
    BadgeSource GetBadgeSource(const ServedContent &control);
    /* An update is served with the application: its Program's RomFS only holds changes on top of the base game's. */
    bool IsServedPatchedProgram(ncm::ProgramId program_id);

    /* content_type is an fssystem::NcaHeader::ContentType. Returns the raw (still encrypted) NCA bytes. */
    Result OpenServedContentStorage(std::shared_ptr<ams::fs::IStorage> *out, ncm::ContentId content_id);
    /* Raw bytes of a served content, for ncm's ReadContentIdFile: ns verifies a whole NCA in 16 KB requests, so the last
     * content's file stays open between them (reopening it each time made it crawl). */
    Result ReadServedContent(ncm::ContentId content_id, s64 offset, void *dst, size_t size);
    /* The update's content when one is served, the base game's otherwise. */
    Result OpenServedProgramContentStorage(std::shared_ptr<ams::fs::IStorage> *out, ncm::ProgramId program_id, fssystem::NcaHeader::ContentType content_type);
    Result OpenServedBaseProgramContentStorage(std::shared_ptr<ams::fs::IStorage> *out, ncm::ProgramId program_id, fssystem::NcaHeader::ContentType content_type);

    /* For the Manager: the program's icon without the badge (implemented with fs_mitm's NCA mounting). */
    Result ReadServedProgramIcon(size_t *out_size, void *dst, size_t dst_size, ncm::ProgramId program_id);
    Result ReadServedProgramDisplayVersion(char *out, size_t out_size, ncm::ProgramId program_id);

    /* For the Manager: the pictures the Desktop Manager put in usbloadernx/arts/ on the game's drive. */
    u8 GetDriveArtKinds(ncm::ProgramId application_id);
    Result ReadDriveArt(size_t *out_size, void *dst, size_t dst_size, ncm::ProgramId application_id, ::usbl::protocol::ArtKind kind);

}
