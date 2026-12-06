import init from "./pkg/rocx.js";
import { createApi } from "./generate.js";

export const {
  generateDocx, editorDemo, resolveDocument, resolveComponent, resolveValue,
  openDocx, compileTemplate, inlineText, createResolvedInline, createResolvedBlockControl,
  validateValue, validateAuthoringId, bookmarkStart, bookmarkEnd,
} = createApi(() => init());
export { ready, lazy, future, deferred, property } from "./boundary.js";
export { declarative } from "./authoring.js";
