//! 辞書は、使われている最中でも置き換えられること。
#[test]
fn a_dictionary_in_use_can_be_replaced() {
    let folder = std::env::temp_dir().join(format!("mk-replace-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("base.dict");
    mk_data::replace_dict(&path, &[1; 100_000]).unwrap();
    let map = |p| unsafe { memmap2::Mmap::map(&std::fs::File::open(p).unwrap()) }.unwrap();
    let old = map(&path);
    mk_data::replace_dict(&path, &[2; 50_000]).unwrap();
    let new = map(&path);
    mk_data::replace_dict(&path, &[3; 10]).unwrap();
    assert_eq!((old[99_999], new[49_999], std::fs::read(&path).unwrap()), (1, 2, vec![3; 10]));
    drop((old, new));
    // 前のものは残らない
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    std::fs::remove_dir_all(&folder).unwrap();
}
