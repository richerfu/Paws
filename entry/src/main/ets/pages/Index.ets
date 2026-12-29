import { KeyboardAvoidMode } from "@kit.ArkUI";
import { NshSurface } from "@nsh/harmonyos";
import { hilog } from "@kit.PerformanceAnalysisKit";
import BuildProfile from "BuildProfile";
import { describeError } from "../common/Errors";
import { pawsHost } from "../components/PawsCoreGateway";

@Entry
@Component
struct Index {
  private surface: NshSurface = new NshSurface(this.getUIContext());
  @State loadError: string = "";
  @State loadFailed: boolean = false;

  aboutToAppear(): void {
    try {
      this.getUIContext().setKeyboardAvoidMode(KeyboardAvoidMode.NONE);
    } catch (_) {}
    this.surface.setErrorHandler((message: string): void => {
      this.reportError(message, !this.surface.isRunning);
    });
    this.startSurface();
  }

  private startSurface(): void {
    if (this.surface.isDisposed) return;
    this.loadError = "";
    this.loadFailed = false;
    try {
      pawsHost().attachSurface(this.surface);
      this.surface.runApp();
      hilog.info(0x0000, "PawsNsh", "Paws pure-Rust surface started");
    } catch (error) {
      this.reportError(describeError(error), true);
    }
  }

  private reportError(message: string, loadFailed: boolean): void {
    hilog.error(0x0000, "PawsNsh", "surface failed (startup=%{public}s) %{public}s", String(loadFailed), message);
    if (this.surface.isDisposed) return;
    // Runtime errors must not leave a developer overlay on a usable release UI.
    if (BuildProfile.DEBUG) this.loadError = message;
    if (loadFailed) this.loadFailed = true;
  }

  aboutToDisappear(): void {
    try {
      pawsHost().detachSurface();
    } catch (_) {}
    this.surface.dispose();
  }

  onBackPress(): boolean {
    return this.surface.onBackPress();
  }

  build() {
    Stack({ alignContent: Alignment.Top }) {
      ContentSlot(this.surface.content)
      if (this.loadFailed) {
        Column({ space: 16 }) {
          Text($r("app.string.surface_load_failed"))
            .fontColor($r("sys.color.ohos_id_color_text_primary"));
          Button($r("app.string.surface_retry"))
            .onClick((): void => { this.startSurface(); });
        }
        .padding(24)
        .width("100%")
        .height("100%")
        .justifyContent(FlexAlign.Center)
        .backgroundColor($r("sys.color.ohos_id_color_background"));
      }
      if (BuildProfile.DEBUG && this.loadError.length > 0) {
        Text(this.loadError)
          .id("paws-load-error")
          .fontSize(13)
          .fontColor("#b42318")
          .backgroundColor("#fff4ed")
          .border({ width: 1, color: "#f9d0c4", radius: 12 })
          .padding({ left: 14, right: 14, top: 10, bottom: 10 })
          .margin({ left: 16, right: 16, top: 52 })
          .maxLines(4)
          .textOverflow({ overflow: TextOverflow.Ellipsis })
          .onClick((): void => { this.loadError = ""; });
      }
    }
    .height("100%")
    .width("100%")
    // The NSH SafeAreaView consumes the measured insets. ArkUI must let its
    // background cover the system bars instead of reserving a second region.
    .expandSafeArea([SafeAreaType.SYSTEM], [SafeAreaEdge.TOP, SafeAreaEdge.BOTTOM])
    .backgroundColor(Color.Transparent)
    .onAreaChange((_previous: Area, current: Area): void => {
      hilog.info(
        0x0000,
        "PawsNsh",
        "surface bounds vp x=%{public}s y=%{public}s w=%{public}s h=%{public}s",
        String(current.globalPosition.x),
        String(current.globalPosition.y),
        String(current.width),
        String(current.height),
      );
    });
  }
}
