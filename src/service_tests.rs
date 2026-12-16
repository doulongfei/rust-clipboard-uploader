use super::*;

fn fixture()->Config{
 Config{upload_url:"https://example.org/upload".into(),auto_watch:true,..Default::default()}
}
fn shot(rev:u64)->Snapshot{
 let mut s=Snapshot::new(vec![1,2,3],1,1,"自动");s.revision=Some(rev);s
}

#[test]
fn independent_copy_is_not_a_duplicate(){
 let cfg=fixture();
 let a=shot(5);
 assert!(duplicate(&a,&shot(5),Duration::ZERO,&cfg));
 assert!(!duplicate(&a,&shot(6),Duration::ZERO,&cfg));
 assert!(!duplicate(&a,&shot(5),Duration::from_secs(5),&cfg));
}
#[test]
fn pause_and_target_switch_freeze_pending_work(){
 let mut cfg=fixture();
 let mut jobs=vec![Job::new("one".into(),shot(3),&cfg,1)];
 invalidate(&mut jobs,&cfg,true);
 assert_eq!(jobs[0].row.status,Status::Frozen);
 jobs[0].row.status=Status::Waiting(Instant::now());
 cfg.upload_url="https://other.example/upload".into();
 invalidate(&mut jobs,&cfg,false);
 assert_eq!(jobs[0].row.status,Status::Frozen);
 assert_ne!(jobs[0].target,cfg.target());
}
#[test]
fn thousand_jobs_keep_original_bytes_and_target(){
 let c=fixture();
 for i in 0u64..1000{
 let mut j=Job::new(i.to_string(),Snapshot::new(i.to_le_bytes().into(),1,2,"自动"),&c,2);
 let original=j.shot.as_ref().unwrap().data.clone();
 j.row.status=Status::Processing;
 j.row.status=Status::Waiting(Instant::now());
 let other=Snapshot::new((i+1).to_le_bytes().into(),1,2,"手动");
 assert_ne!(original,other.data);
 assert!(Arc::ptr_eq(&original,&j.shot.unwrap().data));
 assert_eq!(j.target,c.target());
 }
}
