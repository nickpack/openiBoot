//! On-disk/on-memory HFS+ structures and constants (port of
//! `includes/hfs/hfsplus.h`).

#![allow(non_camel_case_types)]


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub type HFSCatalogNodeID = u32;
pub type OSType = u32;

// Catalog node IDs.
pub const kHFS_ROOT_PARENT_ID: u32 = 1;
pub const kHFS_ROOT_FOLDER_ID: u32 = 2;
pub const kHFS_EXTENTS_FILE_ID: u32 = 3;
pub const kHFS_CATALOG_FILE_ID: u32 = 4;
pub const kHFS_BAD_BLOCK_FILE_ID: u32 = 5;
pub const kHFS_ALLOCATION_FILE_ID: u32 = 6;
pub const kHFS_STARTUP_FILE_ID: u32 = 7;
pub const kHFS_ATTRIBUTES_FILE_ID: u32 = 8;
pub const kHFS_REPAIR_CATALOG_FILE_ID: u32 = 14;
pub const kHFS_BOGUS_EXTENT_FILE_ID: u32 = 15;
pub const kHFS_FIRST_USER_CATALOG_NODE_ID: u32 = 16;

// Common C-style aliases (kept for readability/parity with the original).
pub const kHFSRootParentID: u32 = kHFS_ROOT_PARENT_ID;
pub const kHFSRootFolderID: u32 = kHFS_ROOT_FOLDER_ID;
pub const kHFSExtentsFileID: u32 = kHFS_EXTENTS_FILE_ID;
pub const kHFSCatalogFileID: u32 = kHFS_CATALOG_FILE_ID;
pub const kHFSBadBlockFileID: u32 = kHFS_BAD_BLOCK_FILE_ID;
pub const kHFSAllocationFileID: u32 = kHFS_ALLOCATION_FILE_ID;
pub const kHFSStartupFileID: u32 = kHFS_STARTUP_FILE_ID;
pub const kHFSAttributesFileID: u32 = kHFS_ATTRIBUTES_FILE_ID;
pub const kHFSFirstUserCatalogNodeID: u32 = kHFS_FIRST_USER_CATALOG_NODE_ID;

pub const kBTLeafNode: i8 = -1;
pub const kBTIndexNode: i8 = 0;
pub const kBTHeaderNode: i8 = 1;
pub const kBTMapNode: i8 = 2;

pub const kHFSCaseFolding: u8 = 0xCF;
pub const kHFSBinaryCompare: u8 = 0xBC;

// Catalog record types.
pub const kHFSPlusFolderRecord: i16 = 0x0001;
pub const kHFSPlusFileRecord: i16 = 0x0002;
pub const kHFSPlusFolderThreadRecord: i16 = 0x0003;
pub const kHFSPlusFileThreadRecord: i16 = 0x0004;

// Catalog flags.
pub const kHFSFileLockedBit: u16 = 0x0000;
pub const kHFSFileLockedMask: u16 = 0x0001;
pub const kHFSThreadExistsBit: u16 = 0x0001;
pub const kHFSThreadExistsMask: u16 = 0x0002;
pub const kHFSHasAttributesBit: u16 = 0x0002;
pub const kHFSHasAttributesMask: u16 = 0x0004;
pub const kHFSHasSecurityBit: u16 = 0x0003;
pub const kHFSHasSecurityMask: u16 = 0x0008;
pub const kHFSHasFolderCountBit: u16 = 0x0004;
pub const kHFSHasFolderCountMask: u16 = 0x0010;
pub const kHFSHasLinkChainBit: u16 = 0x0005;
pub const kHFSHasLinkChainMask: u16 = 0x0020;
pub const kHFSHasChildLinkBit: u16 = 0x0006;
pub const kHFSHasChildLinkMask: u16 = 0x0040;

// Attribute record types.
pub const kHFSPlusAttrInlineData: u32 = 0x10;
pub const kHFSPlusAttrForkData: u32 = 0x20;
pub const kHFSPlusAttrExtents: u32 = 0x30;

// Finder-ish constants.
pub const kIsOnDesk: u16 = 0x0001;
pub const kColor: u16 = 0x000E;
pub const kIsShared: u16 = 0x0040;
pub const kHasNoINITs: u16 = 0x0080;
pub const kHasBeenInited: u16 = 0x0100;
pub const kHasCustomIcon: u16 = 0x0400;
pub const kIsStationery: u16 = 0x0800;
pub const kNameLocked: u16 = 0x1000;
pub const kHasBundle: u16 = 0x2000;
pub const kIsInvisible: u16 = 0x4000;
pub const kIsAlias: u16 = 0x8000;

pub const kExtendedFlagsAreInvalid: u16 = 0x8000;
pub const kExtendedFlagHasCustomBadge: u16 = 0x0100;
pub const kExtendedFlagHasRoutingInfo: u16 = 0x0004;

pub const kSymLinkFileType: u32 = 0x736C6E6B; // 'slnk'
pub const kSymLinkCreator: u32 = 0x72686170; // 'rhap'
pub const kHardLinkFileType: u32 = 0x686C6E6B; // 'hlnk'
pub const kHFSPlusCreator: u32 = 0x6866732B; // 'hfs+'

// POSIX mode bits.
pub const S_ISUID: u16 = 0o004000;
pub const S_ISGID: u16 = 0o002000;
pub const S_ISTXT: u16 = 0o001000;
pub const S_IRWXU: u16 = 0o000700;
pub const S_IRUSR: u16 = 0o000400;
pub const S_IWUSR: u16 = 0o000200;
pub const S_IXUSR: u16 = 0o000100;
pub const S_IRWXG: u16 = 0o000070;
pub const S_IRGRP: u16 = 0o000040;
pub const S_IWGRP: u16 = 0o000020;
pub const S_IXGRP: u16 = 0o000010;
pub const S_IRWXO: u16 = 0o000007;
pub const S_IROTH: u16 = 0o000004;
pub const S_IWOTH: u16 = 0o000002;
pub const S_IXOTH: u16 = 0o000001;
pub const S_IFMT: u16 = 0o0170000;
pub const S_IFIFO: u16 = 0o0010000;
pub const S_IFCHR: u16 = 0o0020000;
pub const S_IFDIR: u16 = 0o0040000;
pub const S_IFBLK: u16 = 0o0060000;
pub const S_IFREG: u16 = 0o0100000;
pub const S_IFLNK: u16 = 0o0120000;
pub const S_IFSOCK: u16 = 0o0140000;
pub const S_IFWHT: u16 = 0o0160000;

pub const UF_COMPRESSED: u8 = 0o040;

pub const STR_SIZE_HDR: u16 = 2; // sizeof(uint16_t) in STR_SIZE(str)

pub fn str_size(s: &HFSUniStr255) -> u16 {
    2u16.wrapping_add(2u16.wrapping_mul(s.length))
}

#[derive(Clone, Copy)]
pub struct HFSUniStr255 {
    pub length: u16,
    pub unicode: [u16; 255],
}

impl Default for HFSUniStr255 {
    fn default() -> Self {
        HFSUniStr255 {
            length: 0,
            unicode: [0; 255],
        }
    }
}

impl HFSUniStr255 {
    pub fn as_slice(&self) -> &[u16] {
        let len = (self.length as usize).min(255);
        &self.unicode[..len]
    }
}

#[derive(Clone, Copy, Default)]
pub struct HFSPlusExtentDescriptor {
    pub start_block: u32,
    pub block_count: u32,
}

pub type HFSPlusExtentRecord = [HFSPlusExtentDescriptor; 8];

#[derive(Clone, Copy)]
pub struct HFSPlusForkData {
    pub logical_size: u64,
    pub clump_size: u32,
    pub total_blocks: u32,
    pub extents: HFSPlusExtentRecord,
}

impl Default for HFSPlusForkData {
    fn default() -> Self {
        HFSPlusForkData {
            logical_size: 0,
            clump_size: 0,
            total_blocks: 0,
            extents: [HFSPlusExtentDescriptor::default(); 8],
        }
    }
}

#[derive(Clone, Copy)]
pub struct HFSPlusVolumeHeader {
    pub signature: u16,
    pub version: u16,
    pub attributes: u32,
    pub last_mounted_version: u32,
    pub journal_info_block: u32,
    pub create_date: u32,
    pub modify_date: u32,
    pub backup_date: u32,
    pub checked_date: u32,
    pub file_count: u32,
    pub folder_count: u32,
    pub block_size: u32,
    pub total_blocks: u32,
    pub free_blocks: u32,
    pub next_allocation: u32,
    pub rsrc_clump_size: u32,
    pub data_clump_size: u32,
    pub next_catalog_id: HFSCatalogNodeID,
    pub write_count: u32,
    pub encodings_bitmap: u64,
    pub finder_info: [u32; 8],
    pub allocation_file: HFSPlusForkData,
    pub extents_file: HFSPlusForkData,
    pub catalog_file: HFSPlusForkData,
    pub attributes_file: HFSPlusForkData,
    pub startup_file: HFSPlusForkData,
}

impl Default for HFSPlusVolumeHeader {
    fn default() -> Self {
        HFSPlusVolumeHeader {
            signature: 0,
            version: 0,
            attributes: 0,
            last_mounted_version: 0,
            journal_info_block: 0,
            create_date: 0,
            modify_date: 0,
            backup_date: 0,
            checked_date: 0,
            file_count: 0,
            folder_count: 0,
            block_size: 0,
            total_blocks: 0,
            free_blocks: 0,
            next_allocation: 0,
            rsrc_clump_size: 0,
            data_clump_size: 0,
            next_catalog_id: 0,
            write_count: 0,
            encodings_bitmap: 0,
            finder_info: [0; 8],
            allocation_file: HFSPlusForkData::default(),
            extents_file: HFSPlusForkData::default(),
            catalog_file: HFSPlusForkData::default(),
            attributes_file: HFSPlusForkData::default(),
            startup_file: HFSPlusForkData::default(),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct BTNodeDescriptor {
    pub f_link: u32,
    pub b_link: u32,
    pub kind: i8,
    pub height: u8,
    pub num_records: u16,
    pub reserved: u16,
}

pub const SIZEOF_BT_NODE_DESCRIPTOR: u64 = 14;

#[derive(Clone, Copy)]
pub struct BTHeaderRec {
    pub tree_depth: u16,
    pub root_node: u32,
    pub leaf_records: u32,
    pub first_leaf_node: u32,
    pub last_leaf_node: u32,
    pub node_size: u16,
    pub max_key_length: u16,
    pub total_nodes: u32,
    pub free_nodes: u32,
    pub reserved1: u16,
    pub clump_size: u32,
    pub btree_type: u8,
    pub key_compare_type: u8,
    pub attributes: u32,
    pub reserved3: [u32; 16],
}

impl Default for BTHeaderRec {
    fn default() -> Self {
        BTHeaderRec {
            tree_depth: 0,
            root_node: 0,
            leaf_records: 0,
            first_leaf_node: 0,
            last_leaf_node: 0,
            node_size: 0,
            max_key_length: 0,
            total_nodes: 0,
            free_nodes: 0,
            reserved1: 0,
            clump_size: 0,
            btree_type: 0,
            key_compare_type: 0,
            attributes: 0,
            reserved3: [0; 16],
        }
    }
}

pub const SIZEOF_BT_HEADER_REC: u64 = 106;

#[derive(Clone, Copy)]
pub struct HFSPlusExtentKey {
    pub key_length: u16,
    pub fork_type: u8,
    pub pad: u8,
    pub file_id: HFSCatalogNodeID,
    pub start_block: u32,
}

impl Default for HFSPlusExtentKey {
    fn default() -> Self {
        HFSPlusExtentKey {
            key_length: 10,
            fork_type: 0,
            pad: 0,
            file_id: 0,
            start_block: 0,
        }
    }
}

pub const SIZEOF_HFS_PLUS_EXTENT_KEY: u64 = 12;

#[derive(Clone, Copy)]
pub struct HFSPlusCatalogKey {
    pub key_length: u16,
    pub parent_id: HFSCatalogNodeID,
    pub node_name: HFSUniStr255,
}

impl Default for HFSPlusCatalogKey {
    fn default() -> Self {
        HFSPlusCatalogKey {
            key_length: 6,
            parent_id: 0,
            node_name: HFSUniStr255::default(),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Point {
    pub v: i16,
    pub h: i16,
}

#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub top: i16,
    pub left: i16,
    pub bottom: i16,
    pub right: i16,
}

#[derive(Clone, Copy, Default)]
pub struct FileInfo {
    pub file_type: OSType,
    pub file_creator: OSType,
    pub finder_flags: u16,
    pub location: Point,
    pub reserved_field: u16,
}

#[derive(Clone, Copy, Default)]
pub struct ExtendedFileInfo {
    pub reserved1: [i16; 4],
    pub extended_finder_flags: u16,
    pub reserved2: i16,
    pub put_away_folder_id: i32,
}

#[derive(Clone, Copy, Default)]
pub struct FolderInfo {
    pub window_bounds: Rect,
    pub finder_flags: u16,
    pub location: Point,
    pub reserved_field: u16,
}

#[derive(Clone, Copy, Default)]
pub struct ExtendedFolderInfo {
    pub scroll_position: Point,
    pub reserved1: i32,
    pub extended_finder_flags: u16,
    pub reserved2: i16,
    pub put_away_folder_id: i32,
}

#[derive(Clone, Copy, Default)]
pub struct HFSPlusBSDInfo {
    pub owner_id: u32,
    pub group_id: u32,
    pub admin_flags: u8,
    pub owner_flags: u8,
    pub file_mode: u16,
    /// Union of iNodeNum/linkCount/rawDevice.
    pub special: u32,
}

#[derive(Clone, Copy)]
pub struct HFSPlusCatalogFolder {
    pub record_type: i16,
    pub flags: u16,
    pub valence: u32,
    pub folder_id: HFSCatalogNodeID,
    pub create_date: u32,
    pub content_mod_date: u32,
    pub attribute_mod_date: u32,
    pub access_date: u32,
    pub backup_date: u32,
    pub permissions: HFSPlusBSDInfo,
    pub user_info: FolderInfo,
    pub finder_info: ExtendedFolderInfo,
    pub text_encoding: u32,
    pub folder_count: u32,
}

impl Default for HFSPlusCatalogFolder {
    fn default() -> Self {
        HFSPlusCatalogFolder {
            record_type: 0,
            flags: 0,
            valence: 0,
            folder_id: 0,
            create_date: 0,
            content_mod_date: 0,
            attribute_mod_date: 0,
            access_date: 0,
            backup_date: 0,
            permissions: HFSPlusBSDInfo::default(),
            user_info: FolderInfo::default(),
            finder_info: ExtendedFolderInfo::default(),
            text_encoding: 0,
            folder_count: 0,
        }
    }
}

pub const SIZEOF_HFS_PLUS_CATALOG_FOLDER: u64 = 88;

#[derive(Clone, Copy)]
pub struct HFSPlusCatalogFile {
    pub record_type: i16,
    pub flags: u16,
    pub reserved1: u32,
    pub file_id: HFSCatalogNodeID,
    pub create_date: u32,
    pub content_mod_date: u32,
    pub attribute_mod_date: u32,
    pub access_date: u32,
    pub backup_date: u32,
    pub permissions: HFSPlusBSDInfo,
    pub user_info: FileInfo,
    pub finder_info: ExtendedFileInfo,
    pub text_encoding: u32,
    pub reserved2: u32,
    pub data_fork: HFSPlusForkData,
    pub resource_fork: HFSPlusForkData,
}

impl Default for HFSPlusCatalogFile {
    fn default() -> Self {
        HFSPlusCatalogFile {
            record_type: 0,
            flags: 0,
            reserved1: 0,
            file_id: 0,
            create_date: 0,
            content_mod_date: 0,
            attribute_mod_date: 0,
            access_date: 0,
            backup_date: 0,
            permissions: HFSPlusBSDInfo::default(),
            user_info: FileInfo::default(),
            finder_info: ExtendedFileInfo::default(),
            text_encoding: 0,
            reserved2: 0,
            data_fork: HFSPlusForkData::default(),
            resource_fork: HFSPlusForkData::default(),
        }
    }
}

pub const SIZEOF_HFS_PLUS_CATALOG_FILE: u64 = 248;

#[derive(Clone, Copy)]
pub struct HFSPlusCatalogThread {
    pub record_type: i16,
    pub reserved: i16,
    pub parent_id: HFSCatalogNodeID,
    pub node_name: HFSUniStr255,
}

impl Default for HFSPlusCatalogThread {
    fn default() -> Self {
        HFSPlusCatalogThread {
            record_type: 0,
            reserved: 0,
            parent_id: 0,
            node_name: HFSUniStr255::default(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct HFSPlusAttrForkData {
    pub record_type: u32,
    pub reserved: u32,
    pub the_fork: HFSPlusForkData,
}

impl Default for HFSPlusAttrForkData {
    fn default() -> Self {
        HFSPlusAttrForkData {
            record_type: 0,
            reserved: 0,
            the_fork: HFSPlusForkData::default(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct HFSPlusAttrExtents {
    pub record_type: u32,
    pub reserved: u32,
    pub extents: HFSPlusExtentRecord,
}

impl Default for HFSPlusAttrExtents {
    fn default() -> Self {
        HFSPlusAttrExtents {
            record_type: 0,
            reserved: 0,
            extents: [HFSPlusExtentDescriptor::default(); 8],
        }
    }
}

#[derive(Clone)]
pub enum HFSPlusAttrRecord {
    Inline { size: u32, data: Vec<u8> },
    ForkData(HFSPlusAttrForkData),
    Extents(HFSPlusAttrExtents),
}

impl HFSPlusAttrRecord {
    pub fn record_type(&self) -> u32 {
        match self {
            HFSPlusAttrRecord::Inline { .. } => kHFSPlusAttrInlineData,
            HFSPlusAttrRecord::ForkData(_) => kHFSPlusAttrForkData,
            HFSPlusAttrRecord::Extents(_) => kHFSPlusAttrExtents,
        }
    }
}

#[derive(Clone, Copy)]
pub struct HFSPlusAttrKey {
    pub key_length: u16,
    pub pad: u16,
    pub file_id: u32,
    pub start_block: u32,
    pub name: HFSUniStr255,
}

impl Default for HFSPlusAttrKey {
    fn default() -> Self {
        HFSPlusAttrKey {
            key_length: 0,
            pad: 0,
            file_id: 0,
            start_block: 0,
            name: HFSUniStr255::default(),
        }
    }
}

/// The generic catalog record union used by the C code.
#[derive(Clone)]
pub enum HFSPlusCatalogRecord {
    Folder(HFSPlusCatalogFolder),
    File(HFSPlusCatalogFile),
    FolderThread(HFSPlusCatalogThread),
    FileThread(HFSPlusCatalogThread),
}

impl HFSPlusCatalogRecord {
    pub fn record_type(&self) -> i16 {
        match self {
            HFSPlusCatalogRecord::Folder(_) => kHFSPlusFolderRecord,
            HFSPlusCatalogRecord::File(_) => kHFSPlusFileRecord,
            HFSPlusCatalogRecord::FolderThread(_) => kHFSPlusFolderThreadRecord,
            HFSPlusCatalogRecord::FileThread(_) => kHFSPlusFileThreadRecord,
        }
    }

    pub fn as_folder(&self) -> Option<&HFSPlusCatalogFolder> {
        match self {
            HFSPlusCatalogRecord::Folder(f) => Some(f),
            _ => None,
        }
    }

    pub fn as_folder_mut(&mut self) -> Option<&mut HFSPlusCatalogFolder> {
        match self {
            HFSPlusCatalogRecord::Folder(f) => Some(f),
            _ => None,
        }
    }

    pub fn as_file(&self) -> Option<&HFSPlusCatalogFile> {
        match self {
            HFSPlusCatalogRecord::File(f) => Some(f),
            _ => None,
        }
    }

    pub fn as_file_mut(&mut self) -> Option<&mut HFSPlusCatalogFile> {
        match self {
            HFSPlusCatalogRecord::File(f) => Some(f),
            _ => None,
        }
    }

    pub fn as_thread(&self) -> Option<&HFSPlusCatalogThread> {
        match self {
            HFSPlusCatalogRecord::FolderThread(t) | HFSPlusCatalogRecord::FileThread(t) => Some(t),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct CatalogRecordList {
    pub name: HFSUniStr255,
    pub record: Option<HFSPlusCatalogRecord>,
}

/// Keys in HFS+ B-trees, parsed into their host-endian representations.
#[derive(Clone, Copy)]
pub enum BTreeKey {
    Extent(HFSPlusExtentKey),
    Catalog(HFSPlusCatalogKey),
    Attr(HFSPlusAttrKey),
}

impl BTreeKey {
    pub fn key_length(&self) -> u16 {
        match self {
            BTreeKey::Extent(k) => k.key_length,
            BTreeKey::Catalog(k) => k.key_length,
            BTreeKey::Attr(k) => k.key_length,
        }
    }

    pub fn set_key_length(&mut self, len: u16) {
        match self {
            BTreeKey::Extent(k) => k.key_length = len,
            BTreeKey::Catalog(k) => k.key_length = len,
            BTreeKey::Attr(k) => k.key_length = len,
        }
    }
}

/// Records returned by B-tree data reads.
#[derive(Clone)]
pub enum BTreeRecord {
    Extents(HFSPlusExtentRecord),
    Catalog(HFSPlusCatalogRecord),
    Attr(HFSPlusAttrRecord),
}

impl BTreeRecord {
    pub fn as_catalog(self) -> Option<HFSPlusCatalogRecord> {
        match self {
            BTreeRecord::Catalog(r) => Some(r),
            _ => None,
        }
    }

    pub fn as_extents(self) -> Option<HFSPlusExtentRecord> {
        match self {
            BTreeRecord::Extents(e) => Some(e),
            _ => None,
        }
    }

    pub fn as_attr(self) -> Option<HFSPlusAttrRecord> {
        match self {
            BTreeRecord::Attr(a) => Some(a),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Extent {
    pub start_block: u32,
    pub block_count: u32,
}
