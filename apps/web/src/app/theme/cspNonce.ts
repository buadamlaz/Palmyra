export const CSP_NONCE_META = 'meta[name="csp-nonce"]';

export function readCspNonce(root: ParentNode = document): string | undefined {
  const nonce = root.querySelector<HTMLMetaElement>(CSP_NONCE_META)?.content.trim();
  return nonce === "" ? undefined : nonce;
}

let adopted = false;

/**
 * Gives the response nonce to every `<style>` element that a library adds
 * without one. The server's `style-src` allows only `'self'` and this nonce;
 * antd's own styles get it through ConfigProvider `csp`, but some helpers
 * (rc-util's scrollbar measure, run by every Table) insert a bare `<style>`
 * that the browser blocks and reports. Markup injected through the HTML
 * parser never passes through these methods, so the policy stays strict.
 */
export function adoptStyleNonce(nonce: string | undefined): void {
  if (nonce === undefined || adopted || typeof Node === "undefined") {
    return;
  }
  adopted = true;
  const tag = (node: Node) => {
    if (node instanceof HTMLStyleElement && node.nonce === "") {
      node.nonce = nonce;
    }
  };
  const proto = Node.prototype;
  const append = Object.getOwnPropertyDescriptor(proto, "appendChild") as
    TypedPropertyDescriptor<(node: Node) => Node> | undefined;
  const insert = Object.getOwnPropertyDescriptor(proto, "insertBefore") as
    TypedPropertyDescriptor<(node: Node, child: Node | null) => Node> | undefined;
  const appendOriginal = append?.value;
  const insertOriginal = insert?.value;
  if (appendOriginal === undefined || insertOriginal === undefined) {
    return;
  }
  proto.appendChild = function appendChild<T extends Node>(this: Node, node: T): T {
    tag(node);
    return appendOriginal.call(this, node) as T;
  };
  proto.insertBefore = function insertBefore<T extends Node>(
    this: Node,
    node: T,
    child: Node | null,
  ): T {
    tag(node);
    return insertOriginal.call(this, node, child) as T;
  };
}
