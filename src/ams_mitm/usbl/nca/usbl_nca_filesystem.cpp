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
#include "usbl_nca_filesystem.hpp"
#include "usbl_nca_crypto.hpp"
#include "../usbl_log.hpp"
#include "../usbl_results.hpp"

namespace ams::mitm::usbl::nca {

    namespace {

        /* Hash layers take their tables and a two-block cache from the buffer pool; loader mounts the ExeFS three times at once. */
        /* fssystem retries buffer manager allocations forever, so an undersized buffer manager hangs the reader instead of failing. */
        /* RomFS is served by fs_mitm through ams.mitm's own fssystem creators. */
        constexpr size_t BufferPoolSize        = 2_MB;
        constexpr size_t BufferManagerHeapSize = 2_MB;
        constexpr size_t MaxCacheCount         = 256;
        constexpr size_t BlockSize             = 16_KB;

        alignas(os::MemoryPageSize) constinit u8 g_buffer_pool[BufferPoolSize] = {};
        alignas(os::MemoryPageSize) constinit u8 g_buffer_manager_heap[BufferManagerHeapSize] = {};

        constinit util::TypedStorage<mem::StandardAllocator> g_buffer_allocator = {};
        constinit util::TypedStorage<fssrv::MemoryResourceFromStandardAllocator> g_allocator = {};
        constinit util::TypedStorage<fssystem::FileSystemBufferManager> g_buffer_manager = {};

        constinit util::TypedStorage<fssrv::fscreator::RomFileSystemCreator>       g_rom_fs_creator = {};
        constinit util::TypedStorage<fssrv::fscreator::PartitionFileSystemCreator> g_partition_fs_creator = {};
        constinit util::TypedStorage<fssrv::fscreator::StorageOnNcaCreator>        g_storage_on_nca_creator = {};
        /* Nintendo's own keys and checks, with the module's decompressor: the reader carries it into every storage built on it. */
        constinit util::TypedStorage<fssrv::fscreator::StorageOnNcaCreator>        g_nintendo_storage_on_nca_creator = {};

        /* LZ4 sections (compressed NCAs, games from 20.0.0 on): the decompressor comes from the reader, so this one serves
         * every NCA the module opens. A failure is logged with the block's sizes and edges (bytes that arrive wrong show
         * there); only the first ones, a game may retry. */
        constexpr s32 MaxLoggedDecompressionFailures = 8;
        constinit std::atomic<s32> g_logged_decompression_failures = 0;

        Result DecompressLz4(void *dst, size_t dst_size, const void *src, size_t src_size) {
            const int decompressed = util::DecompressLZ4(dst, dst_size, src, src_size);
            R_SUCCEED_IF(decompressed == static_cast<int>(dst_size));

            if (g_logged_decompression_failures.fetch_add(1) < MaxLoggedDecompressionFailures) {
                const u8 *bytes = static_cast<const u8 *>(src);
                const u8 *tail  = bytes + (src_size >= 8 ? src_size - 8 : 0);
                Log("nca: lz4 block 0x%zx -> 0x%zx failed (%d); starts %02x%02x%02x%02x%02x%02x%02x%02x, ends %02x%02x%02x%02x%02x%02x%02x%02x",
                    src_size, dst_size, decompressed,
                    bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
                    tail[0], tail[1], tail[2], tail[3], tail[4], tail[5], tail[6], tail[7]);
            }
            R_THROW(fs::ResultUnexpectedInCompressedStorageC());
        }

        constexpr fssystem::DecompressorFunction GetDecompressor(fssystem::CompressionType type) {
            return type == fssystem::CompressionType_Lz4 ? DecompressLz4 : nullptr;
        }

        constexpr fssystem::NcaCompressionConfiguration CompressionConfiguration = {
            .get_decompressor = GetDecompressor,
        };

        /* The key derivation failure flag is process-wide; reader creation (header only) is serialized around it. */
        constinit os::SdkMutex g_open_reader_lock;

    }

    void InitializeFileSystem() {
        util::ConstructAt(g_buffer_allocator, g_buffer_pool, BufferPoolSize);
        util::ConstructAt(g_allocator, GetPointer(g_buffer_allocator));

        /* The fssystem allocators and the pooled buffer heap are process-wide and already set up by */
        /* fssystem::InitializeForAtmosphereMitm; re-initializing them would corrupt ams.mitm's own reads. */
        util::ConstructAt(g_buffer_manager);
        R_ABORT_UNLESS(GetReference(g_buffer_manager).Initialize(MaxCacheCount, reinterpret_cast<uintptr_t>(g_buffer_manager_heap), BufferManagerHeapSize, BlockSize));

        util::ConstructAt(g_rom_fs_creator, GetPointer(g_allocator));
        util::ConstructAt(g_partition_fs_creator);
        util::ConstructAt(g_storage_on_nca_creator, GetPointer(g_allocator), GetCryptoConfiguration(), CompressionConfiguration, GetPointer(g_buffer_manager), fs::impl::GetNcaHashGeneratorFactorySelector());
        util::ConstructAt(g_nintendo_storage_on_nca_creator, GetPointer(g_allocator), *fssystem::GetNcaCryptoConfiguration(!spl::IsDevelopment()), CompressionConfiguration, GetPointer(g_buffer_manager), fs::impl::GetNcaHashGeneratorFactorySelector());
    }

    Result OpenNintendoReader(std::shared_ptr<fssystem::NcaReader> *out, std::shared_ptr<fs::IStorage> raw_nca) {
        R_RETURN(GetReference(g_nintendo_storage_on_nca_creator).CreateNcaReader(out, std::move(raw_nca)));
    }

    void LogCompressedSection(const fssystem::NcaReader &reader, s32 section_index, const fssystem::NcaFsHeaderReader &header_reader, fs::IStorage &storage) {
        constexpr s32 MaxLogged = 8;
        static constinit std::atomic<s32> s_logged = 0;
        if (!header_reader.ExistsCompressionLayer() || s_logged.fetch_add(1) >= MaxLogged) {
            return;
        }
        const auto &bucket = header_reader.GetCompressionInfo().bucket;
        fssystem::BucketTree::Header header;
        std::memcpy(std::addressof(header), bucket.header, sizeof(header));
        s64 size = -1;
        R_DISCARD(storage.GetSize(std::addressof(size)));
        Log("nca: section %d compressed: table at 0x%" PRIx64 " (0x%" PRIx64 " bytes, %d entries), section 0x%" PRIx64 " bytes, hash type %d, sparse %d, readable 0x%" PRIx64,
            section_index, static_cast<s64>(bucket.offset), static_cast<s64>(bucket.size), header.entry_count, reader.GetFsSize(section_index),
            static_cast<int>(header_reader.GetHashType()), header_reader.ExistsSparseLayer() ? 1 : 0, size);
    }

    Result OpenReader(std::shared_ptr<fssystem::NcaReader> *out, std::shared_ptr<fs::IStorage> raw_nca) {
        bool is_resigned;
        R_RETURN(OpenReader(out, std::addressof(is_resigned), std::move(raw_nca)));
    }

    Result OpenReader(std::shared_ptr<fssystem::NcaReader> *out, bool *out_is_resigned, std::shared_ptr<fs::IStorage> raw_nca) {
        std::scoped_lock lk(g_open_reader_lock);

        ConsumeKeyGenerationFailure();
        ConsumeResignedHeaderAcceptance();
        R_TRY(GetReference(g_storage_on_nca_creator).CreateNcaReader(out, std::move(raw_nca)));
        R_UNLESS(!ConsumeKeyGenerationFailure(), usbl::ResultKeyGenerationUnavailable());
        *out_is_resigned = ConsumeResignedHeaderAcceptance();
        R_SUCCEED();
    }

    Result OpenSectionFileSystem(std::shared_ptr<fs::fsa::IFileSystem> *out, std::shared_ptr<fssystem::NcaReader> reader, s32 section_index) {
        std::shared_ptr<fs::IStorage> storage;
        std::shared_ptr<fssystem::IAsynchronousAccessSplitter> splitter;
        fssystem::NcaFsHeaderReader header_reader;
        R_TRY(GetReference(g_storage_on_nca_creator).Create(std::addressof(storage), std::addressof(splitter), std::addressof(header_reader), std::move(reader), section_index));

        switch (header_reader.GetFsType()) {
            case fssystem::NcaFsHeader::FsType::PartitionFs: R_RETURN(GetReference(g_partition_fs_creator).Create(out, std::move(storage)));
            case fssystem::NcaFsHeader::FsType::RomFs:       R_RETURN(GetReference(g_rom_fs_creator).Create(out, std::move(storage)));
            default:                                         R_THROW(fs::ResultInvalidNcaFileSystemType());
        }
    }

}
