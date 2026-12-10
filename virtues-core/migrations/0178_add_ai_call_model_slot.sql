-- The role a model call was made for (lite, standard, deep, image, ...), so
-- calls can be counted per role. A model id cannot say this: two roles can
-- use one model, and a call on the owner's ChatGPT plan is logged under the
-- plan's model. NULL on rows written before this column, and wherever the
-- writer could not tell which role asked.
ALTER TABLE app_ai_calls ADD COLUMN model_slot TEXT;
