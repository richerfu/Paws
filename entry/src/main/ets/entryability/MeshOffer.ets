import { Want } from "@kit.AbilityKit";
import { fileIo as fs } from "@kit.CoreFileKit";

export const MESH_OFFER_SAVED_MESSAGE: string = "已收到 EasyTier 授权，请在「设置 → 组网」选择网络";
export const MESH_OFFER_FAILED_MESSAGE: string = "无法保存授权，请在 EasyTier 中重试";

// Only an explicit transfer from the EasyTier app may change a local grant.
// No link parameters are logged or returned to the Rust settings model.
export async function acceptMeshOffer(
  want: Want,
  dir: string,
  notify?: (message: string) => void,
): Promise<string | undefined> {
  const offer = want.parameters?.pawsMeshOffer;
  if (typeof offer !== "string" ||
      want.parameters?.["ohos.aafwk.param.callerBundleName"] !== "com.eazytier.eazytier" ||
      !/^[0-9a-f]{32}\.[0-9]{4,5}\.[0-9a-f]{64}$/.test(offer)) {
    return undefined;
  }
  const fields = offer.split(".");
  const name = dir + "/paws-link-" + fields[0];
  const staging = name + ".tmp";
  let message: string;
  try {
    const file = await fs.open(staging, fs.OpenMode.CREATE | fs.OpenMode.WRITE_ONLY | fs.OpenMode.TRUNC);
    try {
      await fs.write(file.fd, fields[1] + "." + fields[2]);
    } finally {
      await fs.close(file.fd);
    }
    await fs.rename(staging, name);
    message = MESH_OFFER_SAVED_MESSAGE;
  } catch (_) {
    message = MESH_OFFER_FAILED_MESSAGE;
  }
  try {
    notify?.(message);
  } catch (_) {
    // UI toast failures must never be reported as a grant persistence error.
  }
  return message;
}
