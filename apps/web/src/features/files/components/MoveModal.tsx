import { Modal, Skeleton, TreeSelect } from "antd";
import { useId, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../../../shared/errors";
import { useMoveItems } from "../api/mutations";
import { useFolderTree } from "../api/queries";
import type { FolderTree, Selection } from "../types";
import { IconArrowsMove } from "@tabler/icons-react";
import { DialogTitle } from "../../../shared/ui/DialogTitle";

const ROOT = "__root__";

interface TreeNode {
  value: string;
  title: string;
  disabled?: boolean;
  children: TreeNode[];
}

/** Nests the flat tree; a folder being moved and everything under it cannot be the target. */
function buildTree(tree: FolderTree, moving: ReadonlySet<string>, rootTitle: string): TreeNode[] {
  const nodes = new Map<string, TreeNode>();
  const blocked = new Set<string>();
  const root: TreeNode = { value: ROOT, title: rootTitle, children: [] };
  for (const folder of tree.nodes) {
    const isBlocked =
      moving.has(folder.id) || (folder.parentId !== null && blocked.has(folder.parentId));
    if (isBlocked) {
      blocked.add(folder.id);
    }
    const node: TreeNode = { value: folder.id, title: folder.name, children: [] };
    if (isBlocked) {
      node.disabled = true;
    }
    nodes.set(folder.id, node);
    const parent = folder.parentId === null ? root : nodes.get(folder.parentId);
    (parent ?? root).children.push(node);
  }
  return [root];
}

interface MoveModalProps {
  selection: Selection;
  onClose: () => void;
  onMoved: () => void;
}

/** Moves the selected files and folders into another folder. Mount it to open it. */
export function MoveModal({ selection, onClose, onMoved }: MoveModalProps) {
  const { t } = useTranslation("files");
  const fieldId = useId();
  const tree = useFolderTree(true);
  const move = useMoveItems();
  const [target, setTarget] = useState<string | null>(null);
  const moving = useMemo(() => new Set(selection.folderIds), [selection.folderIds]);
  const treeData = useMemo(
    () => (tree.data === undefined ? [] : buildTree(tree.data, moving, t("breadcrumb.root"))),
    [tree.data, moving, t],
  );

  return (
    <Modal
      open
      title={<DialogTitle icon={IconArrowsMove}>{t("move.title")}</DialogTitle>}
      okText={t("move.submit")}
      cancelText={t("actions.cancel")}
      okButtonProps={{ disabled: target === null }}
      confirmLoading={move.isPending}
      onOk={() => {
        if (target === null) {
          return;
        }
        move.mutate(
          { selection, targetFolderId: target === ROOT ? null : target },
          {
            onSuccess: () => {
              onMoved();
              onClose();
            },
          },
        );
      }}
      onCancel={onClose}
      destroyOnHidden
    >
      {move.isError ? <ErrorAlert error={move.error} /> : null}
      {tree.isError ? <ErrorAlert error={tree.error} /> : null}
      <label htmlFor={fieldId} style={{ display: "block", marginBlock: 8 }}>
        {t("move.target")}
      </label>
      {tree.isPending ? (
        <Skeleton.Input active block />
      ) : (
        <TreeSelect
          id={fieldId}
          style={{ width: "100%" }}
          treeData={treeData}
          treeDefaultExpandedKeys={[ROOT]}
          {...(target === null ? {} : { value: target })}
          placeholder={t("move.placeholder")}
          onChange={(value: string) => {
            setTarget(value);
          }}
          showSearch={{ treeNodeFilterProp: "title" }}
        />
      )}
    </Modal>
  );
}
