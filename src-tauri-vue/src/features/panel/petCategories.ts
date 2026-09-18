export interface PetCategoryPreset {
  category_group: string;
  group_label: string;
  category: string;
  category_label: string;
  category_subtype: string;
  category_detail: string;
}

const groups: Record<string, string> = {
  real_animal: "真实动物",
  human_character: "人物角色",
  fantasy_character: "幻想生物",
  mechanical_object: "机械物件",
  plant_nature: "植物自然",
  other: "其他",
};

const categoryGroups: Record<string, string> = {
  canine: "real_animal", feline: "real_animal", rabbit: "real_animal", small_mammal: "real_animal",
  large_mammal: "real_animal", bird: "real_animal", reptile_amphibian: "real_animal",
  aquatic: "real_animal", arthropod: "real_animal", human: "human_character", fantasy: "fantasy_character",
  robot: "mechanical_object", object: "mechanical_object", plant: "plant_nature", custom: "other",
};

const categoryLabels: Record<string, string> = {
  canine: "犬科", feline: "猫科", rabbit: "兔类", small_mammal: "小型哺乳", large_mammal: "大型哺乳",
  bird: "鸟类", reptile_amphibian: "爬行/两栖", aquatic: "水生", arthropod: "节肢", human: "人物",
  fantasy: "幻想", robot: "机器人", object: "拟物/物件", plant: "植物", custom: "自定义",
};

const subtypeGroups: Record<string, Record<string, string>> = {
  canine: { small_dog: "小型犬", medium_dog: "中型犬", large_dog: "大型犬", short_leg_dog: "短腿犬", long_hair_dog: "长毛犬", short_hair_dog: "短毛犬", spitz_dog: "尖耳犬", drop_ear_dog: "垂耳犬", wolf_fox: "狼/狐类" },
  feline: { house_cat: "家猫", orange_cat: "橘猫", long_hair_cat: "长毛猫", short_hair_cat: "短毛猫", kitten: "幼猫", big_cat: "大型猫科" },
  rabbit: { upright_rabbit: "立耳兔", lop_rabbit: "垂耳兔", dwarf_rabbit: "侏儒兔" },
  small_mammal: { hamster: "仓鼠", guinea_pig: "豚鼠", chinchilla: "龙猫", hedgehog: "刺猬", ferret: "雪貂", squirrel: "松鼠" },
  large_mammal: { horse: "马", deer: "鹿", sheep_cow: "羊/牛", panda_bear: "熊猫/熊", elephant: "象" },
  bird: { small_flying_bird: "小型飞鸟", parrot: "鹦鹉", pigeon: "鸽类", poultry: "家禽", waterfowl: "水禽", penguin: "企鹅", raptor: "猛禽" },
  reptile_amphibian: { turtle: "龟", lizard: "蜥蜴", snake: "蛇", gecko: "守宫", frog: "蛙" },
  aquatic: { goldfish: "金鱼", tropical_fish: "热带鱼", jellyfish: "水母", octopus: "章鱼", seahorse: "海马", whale_dolphin: "鲸/海豚" },
  arthropod: { butterfly: "蝴蝶", bee: "蜜蜂", beetle: "甲虫", spider: "蜘蛛", crab_shrimp: "蟹/虾" },
  human: { memorial_person: "纪念人物", q_character: "Q版人物", pixel_person: "像素人物", anime_character: "动漫角色", profession_person: "职业人物", child_person: "儿童", elder_person: "老人" },
  fantasy: { dragon: "龙", elf: "精灵", slime: "史莱姆", unicorn: "独角兽", little_monster: "小怪物", ghost: "幽灵", magic_pet: "魔法宠物" },
  robot: { box_robot: "盒子机器人", humanoid_robot: "人形机器人", mecha: "机甲", device: "设备", vehicle: "载具" },
  object: { plush: "毛绒玩具", cup: "杯子", food: "食物", book: "书本", tool: "工具", furniture: "家具" },
  plant: { potted_plant: "盆栽", flower: "花", sapling: "树苗", succulent: "多肉", mushroom: "蘑菇" },
  custom: { other: "未知/自定义" },
};

export const petCategoryPresets: PetCategoryPreset[] = Object.entries(subtypeGroups).flatMap(
  ([category, subtypes]) => Object.entries(subtypes).map(([category_subtype, category_detail]) => ({
    category_group: categoryGroups[category] ?? "other",
    group_label: groups[categoryGroups[category] ?? "other"],
    category,
    category_label: categoryLabels[category],
    category_subtype,
    category_detail,
  })),
);

export const petCategoryGroups = Object.entries(groups).map(([id, label]) => ({ id, label }));

export function categoryTypes(groupId: string) {
  return Object.entries(categoryLabels)
    .filter(([id]) => (categoryGroups[id] ?? "other") === groupId)
    .map(([id, label]) => ({ id, label }));
}

export function categorySubtypes(categoryId: string) {
  return Object.entries(subtypeGroups[categoryId] ?? {}).map(([id, label]) => ({ id, label }));
}

export function normalizeCategorySelection(value: {
  category_group: string;
  category: string;
  category_subtype: string;
  category_detail: string;
}) {
  const preset = petCategoryPresets.find((item) => item.category_subtype === value.category_subtype);
  if (preset) Object.assign(value, preset);
}
