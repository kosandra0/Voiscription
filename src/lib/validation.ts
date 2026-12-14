// Frontend form validation (Rust validates again; this is for immediate feedback).
import { z } from "zod";

export const apiKeySchema = z
  .string()
  .trim()
  .min(16, "That looks too short for an API key.")
  .max(512, "That looks too long for an API key.")
  .regex(/^\S+$/, "API keys cannot contain spaces or line breaks.");

export const modelIdSchema = z
  .string()
  .trim()
  .max(100)
  .regex(/^[A-Za-z0-9._:@-]*$/, "Model IDs may only contain letters, digits and . _ : @ -");

/** Providers that take the model inside the request body, where IDs such as openai/gpt-oss-20b are valid. */
export const bodyModelIdSchema = z
  .string()
  .trim()
  .max(120)
  .regex(/^[A-Za-z0-9._:@/~-]*$/, "Model IDs may only contain letters, digits and . _ : @ / ~ -");

export const settingsSchema = z.object({
  appearance: z.object({
    cornerRadius: z.number().int().min(0).max(24),
    fontScale: z.number().min(0.85).max(1.3),
    fontFamily: z.string().max(40).optional(),
  }),
});

export const titleSchema = z.string().trim().min(1, "Title cannot be empty.").max(200);
