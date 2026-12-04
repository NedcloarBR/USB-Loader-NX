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
#include "usbl_content_api.hpp"
#include "content/usbl_content_index.hpp"
#include "content/usbl_known_contents.hpp"
#include "storage/usbl_volume.hpp"
#include "storage/usbl_usb_file_storage.hpp"
#include "usbl_results.hpp"

namespace ams::mitm::usbl {

    namespace {

        /* A known content whose drive is not plugged in reports DriveNotConnected instead of "not found". */
        ServedContent ToServedContent(const KnownContent &known) {
            return { .content_id = known.content_id, .program_id = known.program_id, .rights_id = known.rights_id, .key_generation = known.key_generation, .source = known.source, .is_compressed = known.is_compressed };
        }

        Result ToServedResult(Result result, bool is_known) {
            R_UNLESS(!(usbl::ResultContentNotFound::Includes(result) && is_known), usbl::ResultDriveNotConnected());
            R_RETURN(result);
        }

    }

    bool FindServedContent(ServedContent *out, ncm::ContentId content_id) {
        KnownContent known;
        if (!FindKnownContent(std::addressof(known), content_id)) {
            return false;
        }

        *out = ToServedContent(known);
        return true;
    }

    namespace {

        /* With the game plugged in, the index knows whether its update is usable (on the game's drive, see
         * FindIndexedContent); unplugged, the known contents decide as before. */
        /* Whether the console has this update registered (the SD card ncm database), as for an installed game. When the
         * database cannot be read the indexed update is trusted, as before. */
        bool IsRegisteredPatchProgram(ncm::ProgramId program_id, const ncm::ContentId &content_id) {
            ncm::ContentMetaDatabase db;
            if (R_FAILED(ncm::OpenContentMetaDatabase(std::addressof(db), ncm::StorageId::SdCard))) {
                return true;
            }

            ncm::ContentMetaKey key;
            ncm::ContentId registered;
            return R_SUCCEEDED(db.GetLatest(std::addressof(key), GetPatchId(program_id).value)) && key.type == ncm::ContentMetaType::Patch &&
                   R_SUCCEEDED(db.GetContentIdByType(std::addressof(registered), key, ncm::ContentType::Program)) && registered == content_id;
        }

        /* The update on the game's drive is served only once it is registered: with auto_register off, one copied to the
         * drive does not change the game behind the console's back. ncm is asked without the volume lock. */
        ContentLayer GetServedLayer(ncm::ProgramId program_id) {
            ncm::ContentId patch_content_id;
            {
                std::scoped_lock lk(GetVolumeLock());
                IndexedContent content;
                const char *path;
                if (R_FAILED(FindIndexedContent(std::addressof(content), std::addressof(path), program_id, NcaContentType::Program, ContentLayer::Base))) {
                    return ContentLayer::Current;
                }
                if (R_FAILED(FindIndexedContent(std::addressof(content), std::addressof(path), program_id, NcaContentType::Program, ContentLayer::Current)) || !content.is_patch) {
                    return ContentLayer::Base;
                }
                patch_content_id = content.content_id;
            }
            return IsRegisteredPatchProgram(program_id, patch_content_id) ? ContentLayer::Current : ContentLayer::Base;
        }

    }

    namespace {

        constinit os::SdkMutex g_read_lock;
        constinit ncm::ContentId g_read_content_id = {};
        std::shared_ptr<fs::IStorage> g_read_storage;

    }

    Result ReadServedContent(ncm::ContentId content_id, s64 offset, void *dst, size_t size) {
        std::scoped_lock lk(g_read_lock);

        if (g_read_storage == nullptr || g_read_content_id != content_id) {
            g_read_storage.reset();
            R_TRY(OpenServedContentStorage(std::addressof(g_read_storage), content_id));
            g_read_content_id = content_id;
        }

        /* The drive may have been replugged since the file was opened: reopen once. */
        const Result result = g_read_storage->Read(offset, dst, size);
        if (usbl::ResultDriveDetached::Includes(result)) {
            g_read_storage.reset();
            R_TRY(OpenServedContentStorage(std::addressof(g_read_storage), content_id));
            R_RETURN(g_read_storage->Read(offset, dst, size));
        }
        R_RETURN(result);
    }

    bool FindServedProgramContent(ServedContent *out, ncm::ProgramId program_id, fssystem::NcaHeader::ContentType content_type) {
        KnownContent known;
        if (!FindKnownProgramContent(std::addressof(known), program_id, static_cast<u8>(content_type), GetServedLayer(program_id))) {
            return false;
        }

        *out = ToServedContent(known);
        return true;
    }

    BadgeSource GetBadgeSource(const ServedContent &control) {
        KnownContent known;
        if (!FindKnownProgramContent(std::addressof(known), GetApplicationIdOfProgram(control.program_id), static_cast<u8>(NcaContentType::Program), ContentLayer::Base)) {
            return { control.source, control.is_compressed };
        }
        return { known.source, known.is_compressed };
    }

    bool IsServedProgram(ncm::ProgramId program_id) {
        return IsKnownProgram(program_id);
    }

    bool IsServedPatchedProgram(ncm::ProgramId program_id) {
        return IsKnownPatchedProgram(program_id) && GetServedLayer(program_id) == ContentLayer::Current;
    }

    Result OpenServedContentStorage(std::shared_ptr<ams::fs::IStorage> *out, ncm::ContentId content_id) {
        KnownContent known;
        R_RETURN(ToServedResult(OpenIndexedContentStorage(out, content_id), FindKnownContent(std::addressof(known), content_id)));
    }

    Result OpenServedProgramContentStorage(std::shared_ptr<ams::fs::IStorage> *out, ncm::ProgramId program_id, fssystem::NcaHeader::ContentType content_type) {
        R_RETURN(ToServedResult(OpenIndexedContentStorage(out, program_id, content_type, GetServedLayer(program_id)), IsKnownProgram(program_id)));
    }

    Result OpenServedBaseProgramContentStorage(std::shared_ptr<ams::fs::IStorage> *out, ncm::ProgramId program_id, fssystem::NcaHeader::ContentType content_type) {
        R_RETURN(ToServedResult(OpenIndexedContentStorage(out, program_id, content_type, ContentLayer::Base), IsKnownProgram(program_id)));
    }

    namespace {

        /* The Desktop Manager's layout (FORMATS.md), the same folders and extensions as the Manager's own cache. */
        constexpr const char *ArtFolders[]    = { "cover", "box", "spread", "cart" };
        constexpr const char *ArtExtensions[] = { "jpg", "png", "jpg", "png" };
        static_assert(std::size(ArtFolders) == static_cast<size_t>(::usbl::protocol::ArtKind::Count));

        /* Requires the volume lock. The drive the game's Control content is on, if it is mounted. */
        bool FindGameDrive(s32 *out, ncm::ProgramId application_id) {
            IndexedContent content;
            const char *path;
            if (R_FAILED(FindIndexedContent(std::addressof(content), std::addressof(path), application_id, NcaContentType::Control, ContentLayer::Base))) {
                return false;
            }
            *out = content.drive;
            return IsVolumeMounted(content.drive);
        }

        void MakeArtPath(char *out, size_t out_size, s32 drive, ncm::ProgramId application_id, size_t kind) {
            util::SNPrintf(out, out_size, "%d:/usbloadernx/arts/%s/%016" PRIX64 ".%s", drive, ArtFolders[kind], application_id.value, ArtExtensions[kind]);
        }

    }

    u8 GetDriveArtKinds(ncm::ProgramId application_id) {
        std::scoped_lock lk(GetVolumeLock());
        s32 drive;
        if (!FindGameDrive(std::addressof(drive), application_id)) {
            return 0;
        }
        u8 kinds = 0;
        for (size_t kind = 0; kind < std::size(ArtFolders); ++kind) {
            char path[0x80];
            MakeArtPath(path, sizeof(path), drive, application_id, kind);
            if (FILINFO info; f_stat(path, std::addressof(info)) == FR_OK && info.fsize > 0 && info.fsize <= ::usbl::protocol::MaxArtSize) {
                kinds |= static_cast<u8>(1u << kind);
            }
        }
        return kinds;
    }

    Result ReadDriveArt(size_t *out_size, void *dst, size_t dst_size, ncm::ProgramId application_id, ::usbl::protocol::ArtKind kind) {
        R_UNLESS(kind < ::usbl::protocol::ArtKind::Count, usbl::ResultOutOfRange());

        std::scoped_lock lk(GetVolumeLock());
        s32 drive;
        R_UNLESS(FindGameDrive(std::addressof(drive), application_id), usbl::ResultDriveNotConnected());

        char path[0x80];
        MakeArtPath(path, sizeof(path), drive, application_id, static_cast<size_t>(kind));
        FIL file;
        R_TRY(ConvertFatFsResult(f_open(std::addressof(file), path, FA_READ)));
        ON_SCOPE_EXIT { f_close(std::addressof(file)); };

        const size_t size = static_cast<size_t>(f_size(std::addressof(file)));
        R_UNLESS(size <= dst_size, ams::fs::ResultInvalidSize());
        R_TRY(ReadFileAt(std::addressof(file), 0, dst, size));
        *out_size = size;
        R_SUCCEED();
    }

}
