import { ConfigurationConstant, common } from "@kit.AbilityKit";
import { deviceInfo } from "@kit.BasicServicesKit";
import { fileIo, picker } from "@kit.CoreFileKit";
import { util } from "@kit.ArkTS";
import { generateBarcode, scanBarcode, scanCore } from "@kit.ScanKit";
import { image } from "@kit.ImageKit";
import { hilog } from "@kit.PerformanceAnalysisKit";
import { NshHostReply, NshSurface } from "@nsh/harmonyos";
import pawsUi, { UiCommandSession } from "libpaws_ui.so";
import window from "@ohos.window";
import { VpnPlugin } from "../plugins/VpnPlugin";
import { ExportPlugin } from "../plugins/ExportPlugin";
import { describeError, describeUserError } from "../common/Errors";

const INITIAL_DOMAINS: string[] = ["config", "status", "summary", "traffic"];

interface DomainQueryParam {
  domain: string;
}

interface ColdStartParams {
  preferences: UiPreferences;
  initialDomains: Object[];
}

interface UiRequest {
  id: number;
  command: string;
  payload: Object;
}
interface UiEffect {
  kind: string;
  owner: string;
  configRevision: string;
  optionsJson: string;
}
interface DomainRevision {
  domain: string;
  groupKey?: string;
  revision: number;
}
interface StateChanged {
  generation: number;
  revision: number;
  changes: DomainRevision[];
}
interface StateBarrier {
  generation: number;
  required: DomainRevision[];
}
interface StateObservation {
  change: StateChanged;
  barrier: StateBarrier;
}
interface UiResult {
  id: number;
  ok: boolean;
  data?: Object | null;
  error?: string;
  effect?: UiEffect;
  barrier?: StateBarrier;
  stateRefreshError?: string;
}
interface PlatformPayload {
  url?: string;
  name?: string;
  content?: string;
  text?: string;
  pngBase64?: string;
}
export interface UiPreferences {
  language: string;
  theme: string;
  advanced: boolean;
  systemLocale: string;
  systemColorMode?: number;
}
interface ImportedFile {
  name: string;
  content: string;
}
interface ScanFailure {
  code?: number;
}
interface QrPayload {
  source: string;
  pngBase64: string;
}
interface VpnReceiptPayload {
  requestId: number;
}
interface VpnReceipt {
  requestId: number;
  status: string;
  result: boolean;
  error: string;
}
interface UiOperation {
  requestId: number;
  action: string;
}
interface StateQueryPayload {
  domain: string;
  groupKey?: string;
}

let commandSessionSequence: number = 0;

/** Owns cancellable Rust preparation and the namespace of observable requests. */
export class PawsCommandSession {
  readonly commands: UiCommandSession = new UiCommandSession();
  private readonly receiptScope: string = `nsh-${++commandSessionSequence}`;
  private readonly queryResponseChars: Map<number, number> = new Map();
  onOperation?: (requestId: number, action: string) => void;

  requestKey(id: number): string {
    return `${this.receiptScope}:${id}`;
  }
  recordQueryResponse(id: number, chars: number): void {
    this.queryResponseChars.set(id, chars);
  }
  takeQueryResponseChars(id: number): number {
    const chars = this.queryResponseChars.get(id) ?? 0;
    this.queryResponseChars.delete(id);
    return chars;
  }
  close(): void {
    this.queryResponseChars.clear();
    this.commands.close();
  }
}

/** System capability owner. It is created by the Ability, never by a Rust UI bridge. */
export class PawsHostServices {
  readonly vpn: VpnPlugin = new VpnPlugin();
  private readonly context: common.UIAbilityContext;
  private closed: boolean = false;
  private vpnIntentGeneration: number = 0;
  private mainWindow?: window.Window;
  private requestedBarDark?: boolean;
  private barUpdates: Promise<void> = Promise.resolve();
  private surface?: NshSurface;
  private surfaceSession?: PawsCommandSession;
  private surfaceToken: number = 0;
  private retryTimer: number = -1;
  private publishedPreferences: string = "";
  private pendingChanges?: StateChanged;

  constructor(context: common.UIAbilityContext) {
    this.context = context;
    this.vpn.attachHost(context);
  }

  dispose(): void {
    this.detachSurface();
    this.closed = true;
    this.mainWindow = undefined;
    this.vpn.detachHost();
  }

  attachSurface(surface: NshSurface): void {
    this.ensureActive();
    this.detachSurface();
    const token = ++this.surfaceToken;
    const session = new PawsCommandSession();
    session.onOperation = (requestId: number, action: string): void => {
      this.sendSurface("core.operation", { requestId, action } as UiOperation, token);
    };
    this.surface = surface;
    this.surfaceSession = session;
    this.publishedPreferences = "";
    this.pendingChanges = undefined;

    surface.setOpenUrlHandler((uri: string): boolean => {
      if (uri === "paws://open-easytier") {
        void this.context.startAbility({ bundleName: "com.eazytier.eazytier", abilityName: "EntryAbility" })
          .catch((): void => {
            try {
              this.mainWindow?.getUIContext().getPromptAction().showToast({ message: "请先安装 EasyTier" });
            } catch (err) {
              hilog.warn(0x0000, "PawsNsh", "toast display unavailable %{public}s", describeError(err));
            }
          });
        return true;
      }
      const install = uri.match(/^clash:\/\/install-config\?url=([^&]+)$/);
      let clashInstall = false;
      if (install !== null) {
        try {
          clashInstall = /^https?:\/\//.test(decodeURIComponent(install[1]));
        } catch (_) {
          clashInstall = false;
        }
      }
      if (!/^https?:\/\//.test(uri) && !clashInstall) {
        return false;
      }
      void this.context.openLink(uri).catch((error: Error): void => {
        hilog.warn(0x0000, "PawsNsh", "open link failed %{public}s", describeError(error));
      });
      return true;
    });

    surface.handle(
      "core.init",
      (_data: string | number | boolean | object | null, reply: NshHostReply): void => {
        if (!this.isSurfaceActive(token)) {
          reply.reject("Surface session is closed");
          return;
        }
        try {
          reply.resolve(this.buildColdStartParams() as object);
        } catch (error) {
          reply.reject(describeUserError(error));
        }
      },
    );

    const handleRequest = (
      data: string | number | boolean | object | null,
      reply: NshHostReply,
    ): void => {
      void this.handleSurfaceRequest(data, reply, token);
    };
    surface.handle("core.command", handleRequest);
    surface.handle("core.subscribe", handleRequest);
    surface.handle("core.query", handleRequest);

    try {
      const params = this.buildColdStartParams();
      surface.setParams(params as object);
      this.sendSurface("core.init", params as object, token);
      this.publishedPreferences = JSON.stringify(params.preferences);
      this.sendSurface("core.preferences", params.preferences as object, token);
    } catch (error) {
      hilog.warn(
        0x0000,
        "PawsNsh",
        "cold-start initial params skipped %{public}s",
        describeError(error),
      );
    }

    setTimeout((): void => {
      void this.observe(token);
    }, 0);
    setTimeout((): void => {
      void this.runBootstrap(token);
    }, 0);
  }

  detachSurface(): void {
    this.surfaceToken += 1;
    if (this.retryTimer >= 0) {
      clearTimeout(this.retryTimer);
      this.retryTimer = -1;
    }
    const surface = this.surface;
    this.surface = undefined;
    if (surface) {
      for (const name of ["core.init", "core.command", "core.subscribe", "core.query"]) {
        try {
          surface.removeHandler(name);
        } catch (_) {}
      }
      try {
        surface.setOpenUrlHandler(undefined);
      } catch (_) {}
    }
    const session = this.surfaceSession;
    this.surfaceSession = undefined;
    if (session) {
      try {
        session.close();
      } catch (_) {}
    }
    this.publishedPreferences = "";
    this.pendingChanges = undefined;
    try {
      pawsUi.cancelUiRevisionWait();
    } catch (_) {}
  }

  refreshAppearance(): void {
    if (this.closed || !this.surface || this.surface.isDisposed) {
      return;
    }
    this.publishedPreferences = "";
    this.publishPreferences(this.surfaceToken);
  }

  private isSurfaceActive(token: number): boolean {
    return (
      !this.closed &&
      token === this.surfaceToken &&
      this.surface !== undefined &&
      !this.surface.isDisposed &&
      this.surfaceSession !== undefined
    );
  }

  private buildColdStartParams(): ColdStartParams {
    try {
      pawsUi.syncPlatformChanges();
    } catch (_) {}
    const preferences = JSON.parse(pawsUi.queryUiPreferences()) as UiPreferences;
    this.applyPreferences(preferences);
    const initialDomains: Object[] = [];
    for (const domain of INITIAL_DOMAINS) {
      const query: DomainQueryParam = { domain };
      initialDomains.push(
        JSON.parse(pawsUi.queryLocalRuntimeDomain(JSON.stringify(query))) as Object,
      );
    }
    return {
      preferences,
      initialDomains,
    };
  }

  private sendSurface(name: string, data: object, token: number): void {
    if (!this.isSurfaceActive(token)) {
      return;
    }
    try {
      this.surface?.send(name, data);
    } catch (error) {
      hilog.warn(0x0000, "PawsNsh", "surface send %{public}s failed %{public}s", name, describeError(error));
    }
  }

  private async runBootstrap(token: number): Promise<void> {
    if (!this.isSurfaceActive(token) || !this.surfaceSession) {
      return;
    }
    const bootstrap: UiRequest = { id: 0, command: "bootstrap", payload: new Object() };
    try {
      const result = await this.dispatch(bootstrap, this.surfaceSession);
      if (!result.ok) {
        this.sendSurface("core.result", result as object, token);
      }
      if (this.isSurfaceActive(token) && this.surfaceSession) {
        this.publishChanges(this.surfaceSession, token);
      }
    } catch (error) {
      this.sendSurface(
        "core.result",
        { id: 0, ok: false, error: describeUserError(error) } as UiResult as object,
        token,
      );
    }
  }

  private async handleSurfaceRequest(
    data: string | number | boolean | object | null,
    reply: NshHostReply,
    token: number,
  ): Promise<void> {
    const request = (
      typeof data === "object" && data !== null ? data : new Object()
    ) as UiRequest;
    if (!this.isSurfaceActive(token) || !this.surfaceSession) {
      reply.resolve({
        id: Number.isSafeInteger(request?.id) ? request.id : 0,
        ok: false,
        error: "Surface session is closed",
      } as UiResult as object);
      return;
    }
    if (!Number.isSafeInteger(request.id) || request.id < 0 || typeof request.command !== "string") {
      reply.resolve({ id: 0, ok: false, error: "Invalid UI request" } as UiResult as object);
      return;
    }
    const result = await this.executeSurfaceRequest(request, this.surfaceSession, token);
    reply.resolve(result as object);
  }

  private async executeSurfaceRequest(
    request: UiRequest,
    session: PawsCommandSession,
    token: number,
  ): Promise<UiResult> {
    let result: UiResult;
    const subscribe = request.command === "state.subscribe";
    const query = request.command === "state.query";
    try {
      if (subscribe) {
        const change = JSON.parse(
          session.commands.subscribeState(JSON.stringify(request.payload)),
        ) as StateChanged;
        this.emitChanged(change, token);
        result = { id: request.id, ok: true, data: change };
      } else {
        result = await this.dispatch(request, session);
      }
    } catch (error) {
      result = { id: request.id, ok: false, error: describeUserError(error) };
    }
    if (!this.isSurfaceActive(token)) {
      return result;
    }
    if (!subscribe && !query) {
      try {
        this.publishPreferences(token);
        const critical =
          request.command === "vpn.stop" ||
          request.command === "vpn.recover" ||
          request.command === "profiles.cancelImport";
        const observation = this.publishChanges(session, token, critical);
        if (result.ok) {
          result.barrier = observation.barrier;
        }
      } catch (error) {
        // The operation already completed. A failed read cannot turn a saved
        // mutation into an apparent failure which the user might resubmit.
        if (result.ok) {
          result.stateRefreshError = `Operation completed, but state refresh failed: ${describeUserError(error)}`;
        }
      }
    }
    const queryChars = session.takeQueryResponseChars(request.id);
    if (query && queryChars >= 64 * 1024) {
      const payload = request.payload as StateQueryPayload;
      hilog.info(
        0x0000,
        "PawsNsh",
        "domain %{public}s group %{public}s result prepared %{public}d chars",
        payload.domain,
        payload.groupKey ?? "",
        queryChars,
      );
    }
    return result;
  }

  private publishPreferences(token: number): void {
    if (!this.isSurfaceActive(token)) {
      return;
    }
    const started = Date.now();
    const json = pawsUi.queryUiPreferences();
    const elapsed = Date.now() - started;
    if (elapsed >= 16) {
      hilog.warn(0x0000, "PawsNsh", "preferences query blocked host for %{public}d ms", elapsed);
    }
    if (json === this.publishedPreferences) {
      return;
    }
    const preferences = JSON.parse(json) as UiPreferences;
    this.applyPreferences(preferences);
    this.publishedPreferences = json;
    this.sendSurface("core.preferences", preferences as object, token);
  }

  private emitChanged(change: StateChanged, token: number = this.surfaceToken): void {
    const previous = this.pendingChanges;
    const versions = new Map<string, DomainRevision>();
    if (previous?.generation === change.generation) {
      for (const item of previous.changes) {
        versions.set(`${item.domain}\u0000${item.groupKey ?? ""}`, item);
      }
    }
    for (const item of change.changes) {
      versions.set(`${item.domain}\u0000${item.groupKey ?? ""}`, item);
    }
    const pending: StateChanged = {
      generation: change.generation,
      revision: change.revision,
      changes: Array.from(versions.values()),
    };
    this.pendingChanges = pending;
    if (pending.changes.length) {
      this.sendSurface("core.changed", pending as object, token);
    }
    this.pendingChanges = undefined;
  }

  private publishChanges(
    session: PawsCommandSession,
    token: number,
    criticalOnly: boolean = false,
  ): StateObservation {
    // Only metadata is copied synchronously. Domain reads are explicit async
    // queries, so a pending rules load cannot hold up Stop or cancellation.
    const observation = JSON.parse(session.commands.observeState(criticalOnly)) as StateObservation;
    this.emitChanged(observation.change, token);
    return observation;
  }

  private async observe(token: number): Promise<void> {
    if (!this.isSurfaceActive(token) || !this.surfaceSession) {
      return;
    }
    const session = this.surfaceSession;
    try {
      this.publishPreferences(token);
      let revision = String(this.publishChanges(session, token).change.revision);
      while (this.isSurfaceActive(token)) {
        const observed = await pawsUi.waitForUiRevision(revision);
        if (this.isSurfaceActive(token)) {
          this.publishPreferences(token);
          if (observed !== revision) {
            revision = String(this.publishChanges(session, token).change.revision);
          }
        }
      }
    } catch (error) {
      if (this.isSurfaceActive(token)) {
        this.sendSurface(
          "core.result",
          { id: 0, ok: false, error: describeUserError(error) } as UiResult as object,
          token,
        );
        this.retryTimer = setTimeout((): void => {
          void this.observe(token);
        }, 1000);
      }
    }
  }

  attachMainWindow(mainWindow: window.Window): void {
    this.mainWindow = mainWindow;
    this.requestedBarDark = undefined;
  }

  ensureActive(): void {
    if (this.closed) {
      throw new Error("Paws Ability session is closed");
    }
  }

  async dispatch(request: UiRequest, session: PawsCommandSession): Promise<UiResult> {
    this.ensureActive();
    if (request.command === "vpn.confirm") {
      const originalId = this.receiptRequestId(request);
      const lookup = this.vpn.lookupHostOperation(session.requestKey(originalId));
      const receipt: VpnReceipt = {
        requestId: originalId,
        status: lookup.status === "found" ? lookup.operationStatus : "unavailable",
        result: lookup.result,
        error: lookup.error,
      };
      return { id: request.id, ok: true, data: receipt };
    }
    const recover = request.command === "vpn.recover";
    const vpnIntent =
      recover ||
      request.command === "vpn.start" ||
      request.command === "vpn.stop" ||
      request.command === "vpn.restart";
    const generation = vpnIntent ? ++this.vpnIntentGeneration : this.vpnIntentGeneration;
    if (!vpnIntent) {
      return this.dispatchCommand(request, session, false, generation);
    }
    const originalId = recover ? this.receiptRequestId(request) : request.id;
    const coreRequest: UiRequest = recover
      ? { id: request.id, command: "vpn.stop", payload: new Object() }
      : request;
    const operationId = this.vpn.submitHostOperation(
      session.requestKey(request.id),
      request.command,
      JSON.stringify(request.payload),
      async (): Promise<boolean> => {
        const result = await this.dispatchCommand(coreRequest, session, true, generation);
        if (!result.ok) {
          throw new Error(result.error ?? "VPN command failed");
        }
        return true;
      },
    );
    const terminal = await this.vpn.finishHostOperation(operationId);
    const receipt: VpnReceipt = {
      requestId: originalId,
      status: terminal.status,
      result: terminal.result,
      error: terminal.error,
    };
    return {
      id: request.id,
      ok: terminal.status === "succeeded" && terminal.result,
      data: recover ? receipt : null,
      error: terminal.error || undefined,
    };
  }

  private receiptRequestId(request: UiRequest): number {
    const id = (request.payload as VpnReceiptPayload).requestId;
    if (!Number.isSafeInteger(id) || id < 1) {
      throw new Error("A valid original VPN requestId is required");
    }
    return id;
  }

  private async dispatchCommand(
    request: UiRequest,
    session: PawsCommandSession,
    vpnIntent: boolean,
    generation: number,
  ): Promise<UiResult> {
    if (request.command === "state.query") {
      const response = await session.commands.queryState(JSON.stringify(request.payload));
      const parsedAt = Date.now();
      const data = JSON.parse(response) as Object;
      const elapsed = Date.now() - parsedAt;
      session.recordQueryResponse(request.id, response.length);
      if (elapsed >= 16 || response.length >= 64 * 1024) {
        const query = request.payload as StateQueryPayload;
        hilog.info(
          0x0000,
          "PawsNsh",
          "domain %{public}s group %{public}s query parsed %{public}d chars in %{public}d ms",
          query.domain,
          query.groupKey ?? "",
          response.length,
          elapsed,
        );
      }
      return { id: request.id, ok: true, data };
    }
    const payload = request.payload as PlatformPayload;
    if (request.command === "platform.scan") {
      try {
        const result = await scanBarcode.startScanForResult(this.context, {
          scanTypes: [scanCore.ScanType.QR_CODE],
          enableMultiMode: false,
          enableAlbum: true,
        });
        return { id: request.id, ok: true, data: result.originalValue.trim() };
      } catch (error) {
        if ((error as ScanFailure).code === 1000500002) {
          return { id: request.id, ok: true, data: "" };
        }
        throw new Error(describeUserError(error));
      }
    }
    if (request.command === "platform.importFile") {
      const imported = await this.importFile();
      return { id: request.id, ok: true, data: imported };
    }
    if (request.command === "platform.qr") {
      const text = payload.text ?? "";
      if (!text.length || text.length > 4096) {
        throw new Error("QR content must contain between 1 and 4096 characters");
      }
      const options: generateBarcode.CreateOptions = {
        scanType: scanCore.ScanType.QR_CODE,
        width: 640,
        height: 640,
        margin: 4,
        level: generateBarcode.ErrorCorrectionLevel.LEVEL_M,
      };
      const bitmap: image.PixelMap = await generateBarcode.createBarcode(text, options);
      try {
        const packer = image.createImagePacker();
        try {
          const packing: image.PackingOption = { format: "image/png", quality: 100 };
          const png: ArrayBuffer = await packer.packing(bitmap, packing);
          const pngBase64 = new util.Base64Helper().encodeToStringSync(new Uint8Array(png));
          const data: QrPayload = { source: `data:image/png;base64,${pngBase64}`, pngBase64 };
          const response: UiResult = { id: request.id, ok: true, data };
          return response;
        } finally {
          await packer.release();
        }
      } finally {
        await bitmap.release();
      }
    }
    if (request.command === "platform.exportQr") {
      await new ExportPlugin().exportImage({
        suggestedName: payload.name ?? "profile",
        pngBase64: payload.pngBase64 ?? "",
      });
      return { id: request.id, ok: true, data: null };
    }
    if (request.command === "platform.openUrl") {
      const install = payload.url?.match(/^clash:\/\/install-config\?url=([^&]+)$/);
      const clashInstall =
        install !== null &&
        install !== undefined &&
        /^https?:\/\//.test(decodeURIComponent(install[1]));
      if (!payload.url || (!/^https?:\/\//.test(payload.url) && !clashInstall)) {
        throw new Error("An absolute HTTP or HTTPS URL or a Clash install-config link is required");
      }
      await this.context.openLink(payload.url);
      return { id: request.id, ok: true, data: null };
    }
    if (request.command === "platform.export") {
      const name = payload.name ?? "Paws";
      const exportKind = /\.ya?ml$/i.test(name)
        ? "profile"
        : /\.log$/i.test(name)
          ? "log"
          : "backup";
      await new ExportPlugin().exportText({
        exportKind,
        suggestedName: name,
        content: payload.content ?? "",
      });
      return { id: request.id, ok: true, data: null };
    }
    const response = await session.commands.dispatch(JSON.stringify(request));
    const parsedAt = Date.now();
    const result = JSON.parse(response) as UiResult;
    const parseDuration = Date.now() - parsedAt;
    if (parseDuration >= 16 || response.length >= 256 * 1024) {
      hilog.info(
        0x0000,
        "PawsNsh",
        "command %{public}s parsed %{public}d chars in %{public}d ms",
        request.command,
        response.length,
        parseDuration,
      );
    }
    this.ensureActive();
    if (vpnIntent && generation !== this.vpnIntentGeneration) {
      throw new Error("VPN request was superseded");
    }
    if (result.ok && result.effect) {
      const effect = result.effect;
      if (vpnIntent) {
        session.onOperation?.(request.id, effect.kind);
        await this.applyEffect(effect);
      } else {
        const operationId = this.vpn.submitHostOperation(
          session.requestKey(request.id),
          `effect:${effect.kind}`,
          JSON.stringify(effect),
          (): Promise<void> => this.applyEffect(effect),
        );
        session.onOperation?.(request.id, effect.kind);
        const terminal = await this.vpn.finishHostOperation(operationId);
        if (terminal.status !== "succeeded" || !terminal.result) {
          throw new Error(
            terminal.error || "Configuration saved, but its VPN operation is unconfirmed",
          );
        }
      }
    }
    return result;
  }

  private async applyEffect(effect: UiEffect): Promise<void> {
    if (effect.kind === "start") {
      await this.startPreparedEffect(effect);
    } else if (effect.kind === "restart") {
      if (effect.owner.length === 0) {
        await this.startPreparedEffect(effect);
      } else if (
        !(await this.vpn.requestRestartVpn(effect.owner, effect.configRevision, effect.optionsJson))
      ) {
        throw new Error(
          "Changes were saved, but the VPN session changed before they could be applied.",
        );
      }
    } else if (effect.kind === "stop") {
      if (effect.owner.length === 0) {
        if (!(await this.vpn.requestStopVpn())) {
          throw new Error("VPN Stop was superseded before completion");
        }
      } else if (!(await this.vpn.requestStopVpnIfCurrent(effect.owner, effect.configRevision))) {
        throw new Error(
          "Changes were saved, but the VPN session changed before it could be stopped.",
        );
      }
    } else {
      throw new Error(`Unsupported VPN effect '${effect.kind}'`);
    }
  }

  private async startPreparedEffect(effect: UiEffect): Promise<void> {
    if (!pawsUi.isRuntimeConfigRevisionCurrent(effect.configRevision)) {
      throw new Error("Configuration changed while preparing VPN. Retry Start.");
    }
    await this.vpn.requestStartVpn(effect.optionsJson);
  }

  applyPreferences(preferences: UiPreferences): void {
    this.ensureActive();
    if (deviceInfo.deviceType === "2in1") {
      return;
    }
    // NSH owns the app's appearance and explicit control colors. Changing the
    // Ability color mode would also rebuild ArkUI's global resource theme.
    // System pickers retain the actual system appearance.
    const dark =
      preferences.theme === "dark" ||
      (preferences.theme === "system" &&
        preferences.systemColorMode === ConfigurationConstant.ColorMode.COLOR_MODE_DARK);
    const target = this.mainWindow;
    if (!target || this.requestedBarDark === dark) {
      return;
    }
    this.requestedBarDark = dark;
    // Coalesce queued transitions and keep the last completed platform write
    // in the same order as preferences. A slow old write cannot win last.
    this.barUpdates = this.barUpdates
      .then(async (): Promise<void> => {
        if (this.closed || this.mainWindow !== target || this.requestedBarDark !== dark) {
          return;
        }
        await target.setWindowBackgroundColor("#00000000");
        if (this.closed || this.mainWindow !== target || this.requestedBarDark !== dark) {
          return;
        }
        const content = dark ? "#ffffffff" : "#ff000000";
        await target.setWindowSystemBarProperties({
          statusBarColor: "#00000000",
          navigationBarColor: "#00000000",
          statusBarContentColor: content,
          navigationBarContentColor: content,
        });
      })
      .catch((error: Error): void => {
        if (this.mainWindow === target && this.requestedBarDark === dark) {
          this.requestedBarDark = undefined;
        }
        hilog.warn(
          0x0000,
          "PawsNsh",
          "system bar appearance failed %{public}s",
          describeError(error),
        );
      });
  }

  private async importFile(): Promise<ImportedFile | null> {
    const options = new picker.DocumentSelectOptions();
    options.maxSelectNumber = 1;
    const uris = await new picker.DocumentViewPicker(this.context).select(options);
    if (!uris.length) {
      return null;
    }
    const file = await fileIo.open(uris[0], fileIo.OpenMode.READ_ONLY);
    try {
      const size = (await fileIo.stat(file.fd)).size;
      if (size < 1 || size > 16 * 1024 * 1024) {
        throw new Error("Import file must contain between 1 byte and 16 MiB");
      }
      const bytes = new ArrayBuffer(size);
      const read = await fileIo.read(file.fd, bytes);
      if (read !== size) {
        throw new Error("Import file could not be read completely");
      }
      const name = decodeURIComponent(uris[0].slice(uris[0].lastIndexOf("/") + 1));
      return {
        name,
        content: util.TextDecoder.create("utf-8").decodeToString(new Uint8Array(bytes)),
      };
    } finally {
      await fileIo.close(file);
    }
  }
}

let currentHost: PawsHostServices | undefined;

export function installPawsHost(context: common.UIAbilityContext): PawsHostServices {
  currentHost?.dispose();
  currentHost = new PawsHostServices(context);
  return currentHost;
}

export function pawsHost(): PawsHostServices {
  if (!currentHost) {
    throw new Error("Paws Ability services are not initialized");
  }
  currentHost.ensureActive();
  return currentHost;
}
