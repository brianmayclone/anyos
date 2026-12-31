// SPDX-License-Identifier: MIT
//! `DRIVER_INITIALIZATION_DATA`: what a display driver with 3D registers. A
//! version, then its functions in this order, after Microsoft's public
//! description of dispmprt.h. Works on plain numbers, also in host tests.

/// Places in the table, without "DxgkDdi" before each name
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Place {
    AddDevice, StartDevice, StopDevice, RemoveDevice, DispatchIoRequest, InterruptRoutine, DpcRoutine,
    QueryChildRelations, QueryChildStatus, QueryDeviceDescriptor, SetPowerState, NotifyAcpiEvent,
    ResetDevice, Unload, QueryInterface, ControlEtwLogging, QueryAdapterInfo, CreateDevice,
    CreateAllocation, DestroyAllocation, DescribeAllocation, GetStandardAllocationDriverData,
    AcquireSwizzlingRange, ReleaseSwizzlingRange, Patch, SubmitCommand, PreemptCommand, BuildPagingBuffer,
    SetPalette, SetPointerPosition, SetPointerShape, ResetFromTimeout, RestartFromTimeout, Escape,
    CollectDbgInfo, QueryCurrentFence, IsSupportedVidPn, RecommendFunctionalVidPn, EnumVidPnCofuncModality,
    SetVidPnSourceAddress, SetVidPnSourceVisibility, CommitVidPn, UpdateActiveVidPnPresentPath,
    RecommendMonitorModes, RecommendVidPnTopology, GetScanLine, StopCapture, ControlInterrupt,
    CreateOverlay, DestroyDevice, OpenAllocation, CloseAllocation, Render, Present, UpdateOverlay,
    FlipOverlay, DestroyOverlay, CreateContext, DestroyContext, LinkDevice, SetDisplayPrivateDriverFormat,
    DescribePageTable, UpdatePageTable, UpdatePageDirectory, MovePageDirectory, SubmitRender,
    CreateAllocation2, RenderKm, Reserved, QueryVidPnHWCapability, SetPowerComponentFState,
    QueryDependentEngineGroup, QueryEngineStatus, ResetEngine, StopDeviceAndReleasePostDisplayOwnership,
    SystemDisplayEnable, SystemDisplayWrite, CancelCommand, GetChildContainerId, PowerRuntimeControlRequest,
    SetVidPnSourceAddressWithMultiPlaneOverlay, NotifySurpriseRemoval, GetNodeMetadata, SetPowerPState,
    ControlInterrupt2, CheckMultiPlaneOverlaySupport, CalibrateGpuClock, FormatHistoryBuffer, RenderGdi,
    SubmitCommandVirtual, SetRootPageTable, GetRootPageTableSize, MapCpuHostAperture, UnmapCpuHostAperture,
    CheckMultiPlaneOverlaySupport2, CreateProcess, DestroyProcess,
    SetVidPnSourceAddressWithMultiPlaneOverlay2, Reserved1, Reserved2, PowerRuntimeSetDeviceHandle,
    SetStablePowerState, SetVideoProtectedRegion, CheckMultiPlaneOverlaySupport3,
    SetVidPnSourceAddressWithMultiPlaneOverlay3, PostMultiPlaneOverlayPresent,
    ValidateUpdateAllocationProperty, ControlModeBehavior, UpdateMonitorLinkInfo, CreateHwContext,
    DestroyHwContext, CreateHwQueue, DestroyHwQueue, SubmitCommandToHwQueue, SwitchToHwContextList,
    ResetHwEngine, CreatePeriodicFrameNotification, DestroyPeriodicFrameNotification, SetTimingsFromVidPn,
    SetTargetGamma, SetTargetContentType, SetTargetAnalogCopyProtection, SetTargetAdjustedColorimetry,
    DisplayDetectControl, QueryConnectionChange, ExchangePreStartInfo, GetMultiPlaneOverlayCaps,
    GetPostCompositionCaps, UpdateHwContextState, CreateProtectedSession, DestroyProtectedSession,
    SetSchedulingLogBuffer, SetupPriorityBands, NotifyFocusPresent, SetContextSchedulingProperties,
    SuspendContext, ResumeContext, SetVirtualMachineData, BeginExclusiveAccess, EndExclusiveAccess,
    QueryDiagnosticTypesSupport, ControlDiagnosticReporting, ResumeHwEngine, SignalMonitoredFence,
    PresentToHwQueue, ValidateSubmitCommand, SetTargetAdjustedColorimetry2, SetTrackedWorkloadPowerLevel,
    SaveMemoryForHotUpdate, RestoreMemoryForHotUpdate, CollectDiagnosticInfo, Reserved3, ControlInterrupt3,
    SetFlipQueueLogBuffer, UpdateFlipQueueLog, CancelQueuedFlips, SetInterruptTargetPresentId,
    SetAllocationBackingStore, CreateCpuEvent, DestroyCpuEvent, CancelFlips, CreateNativeFence,
    DestroyNativeFence, UpdateMonitoredValues, UpdateCurrentValuesFromCpu, CreateDoorbell, ConnectDoorbell,
    DisconnectDoorbell, DestroyDoorbell, NotifyWorkSubmission, Reserved4, CreateMemoryBasis,
    DestroyMemoryBasis, StartDirtyTracking, StopDirtyTracking, QueryDirtyBitData, PrepareLiveMigration,
    SaveImmutableMigrationData, SaveMutableMigrationData, EndLiveMigration, RestoreImmutableMigrationData,
    RestoreMutableMigrationData, WriteVirtualizedInterrupt, SetVirtualGpuResources2,
    SetVirtualFunctionPauseState, OpenNativeFence, CloseNativeFence, SetNativeFenceLogBuffer,
    UpdateNativeFenceLogs, CollectDbgInfo2, NotifyContextPriorityChange, ResetDisplayEngine,
}

/// The most functions of any version here
pub const MOST: usize = Place::ResetDisplayEngine as usize + 1;

/// Version, and the first place that it does not have. A driver has a table of
/// just this length, so nothing may be read behind it.
const VERSIONS: [(u32, Place); 20] = [
    (0x1052, Place::DescribePageTable), // Vista
    (0x1053, Place::DescribePageTable),
    (0x2005, Place::SetPowerComponentFState), // 7
    (0x300e, Place::GetNodeMetadata), // 8
    (0x4002, Place::RenderGdi), // WDDM 1.3
    (0x4003, Place::RenderGdi),
    (0x5023, Place::CheckMultiPlaneOverlaySupport3), // 2.0
    (0x6003, Place::CreateHwContext),
    (0x6010, Place::CreateHwContext),
    (0x6011, Place::CreateHwContext),
    (0x700a, Place::UpdateHwContextState), // 2.2
    (0x8001, Place::SetSchedulingLogBuffer),
    (0x9006, Place::SignalMonitoredFence), // 2.4
    (0xa00b, Place::SaveMemoryForHotUpdate),
    (0xb004, Place::ControlInterrupt3), // 2.6
    (0xc004, Place::SetFlipQueueLogBuffer),
    (0xd001, Place::SetFlipQueueLogBuffer), // 2.8
    (0xe003, Place::SetAllocationBackingStore),
    (0xf003, Place::CreateNativeFence), // 3.0
    (0x1_0004, Place::CreateMemoryBasis),
];

/// WDDM 2.0, the first with addresses of the card for each process
pub const FIRST: u32 = 0x5023;

/// How many functions a driver of this version has. None for a version that is
/// not known, because its length is not known either.
pub fn functions(version: u32) -> Option<usize> {
    if version == 0x1_1007 {
        return Some(MOST);
    }
    VERSIONS.iter().find(|(v, _)| *v == version).map(|(_, end)| *end as usize)
}

/// Functions of one driver. Those its version does not have are 0.
#[derive(Clone)]
pub struct Table {
    pub version: u32,
    functions: [u64; MOST],
}

/// Without these no work gets to the card and none comes back.
const REQUIRED: [Place; 23] = [
    Place::AddDevice, Place::StartDevice, Place::StopDevice, Place::RemoveDevice, Place::InterruptRoutine,
    Place::DpcRoutine, Place::QueryAdapterInfo, Place::CreateDevice, Place::DestroyDevice,
    Place::CreateAllocation, Place::DestroyAllocation, Place::OpenAllocation, Place::CloseAllocation,
    Place::BuildPagingBuffer, Place::SubmitCommand, Place::PreemptCommand, Place::ResetFromTimeout,
    Place::RestartFromTimeout, Place::CreateContext, Place::DestroyContext, Place::SubmitCommandVirtual,
    Place::SetRootPageTable, Place::CreateProcess,
];

impl Table {
    /// `read` gets one function by its place, `code` tells whether an address
    /// lies in executable memory of the driver.
    pub fn new(
        version: u32, read: impl Fn(usize) -> u64, code: impl Fn(u64) -> bool,
    ) -> Result<Self, &'static str> {
        let count = functions(version).ok_or("unknown interface version")?;
        if version < FIRST {
            return Err("older than WDDM 2.0");
        }
        let mut table = Self { version, functions: [0; MOST] };
        for (i, function) in table.functions[..count].iter_mut().enumerate() {
            *function = read(i);
            // Some places are reserved, and a driver may leave anything there.
            if *function != 0 && !code(*function) {
                if RESERVED.iter().any(|r| *r as usize == i) {
                    *function = 0;
                    continue;
                }
                return Err("a function lies outside the driver");
            }
        }
        if REQUIRED.iter().any(|p| table.get(*p).is_none()) {
            return Err("a required function is missing");
        }
        Ok(table)
    }

    /// By number, for the first ones, which every display driver has
    pub fn first(&self, i: usize) -> u64 {
        self.functions[i]
    }
    pub fn get(&self, place: Place) -> Option<u64> {
        Some(self.functions[place as usize]).filter(|f| *f != 0)
    }
}

const RESERVED: [Place; 11] = [
    Place::DescribePageTable, Place::UpdatePageTable, Place::UpdatePageDirectory, Place::MovePageDirectory,
    Place::SubmitRender, Place::CreateAllocation2, Place::Reserved, Place::Reserved1, Place::Reserved2,
    Place::Reserved3, Place::Reserved4,
];
