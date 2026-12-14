import { doThrow } from "./lib/thrower.js";
import { boom } from "dep";

function main() {
	doThrow();
	boom();
}